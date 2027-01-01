//! The displayer running (docs/face.md, 「The native displayer」): the roads it hears on — the face
//! server's saves and the speech engine's events — each held open by a task of its own and opened again
//! with growing waits, and the one loop that tells the face what they say, draws when the drawing may
//! change and sleeps in between.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bmo_face_core::drawing::Drawing;
use bmo_face_core::geometry::Point;
use bmo_face_core::hearing::Heard as Frames;
use serde_json::Value;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::{sleep, sleep_until};

use crate::alsa::Pcm;
use crate::coming::hear_line;
use crate::config::{Config, Sound as SoundSetting};
use crate::engine::{SpeechEngine, SpeechSlot, Unasked};
use crate::face::Face;
use crate::gaze;
use crate::http::Fault;
use crate::journal::{say, seconds};
use crate::listener::{
  Backoff, Cursor, ENGINE_SILENCE, Heard, SILENCE, Standing, heard, standing, superseded,
};
use crate::panel::{Card, Panel};
use crate::playback;
use crate::render::Canvas;
use crate::seat::{Seat, SeatEvent};
use crate::server::FaceServer;
use crate::sound::{self, Sound};

/// The size the frames are written at, the panel the displayer is first made for.
pub const FRAMES_SIZE: (u32, u32) = (1024, 600);
/// The breath between one briefing ending and the next one waiting behind it starting, as every listener
/// takes it.
const BREATH: Duration = Duration::from_millis(600);

/// Where the drawings go.
pub enum Output {
  /// The panel, taken through the seat.
  Panel,
  /// PNG files in a folder, one a drawing shown.
  Frames(PathBuf),
}

/// What the roads tell the loop.
enum Event {
  Document(Value),
  /// The saves stream opened again after its first opening.
  SavesAgain,
  Heard(Heard),
  /// Further frames of a talk's line's sound, from its frame `from` on.
  LineHeard {
    id: i64,
    from: usize,
    heard: Vec<Frames>,
  },
  Ready {
    id: u64,
    sound: Sound,
    pcm: Option<Pcm>,
  },
  Ended {
    id: u64,
    fault: Option<String>,
  },
  Gaze(Point),
  Seat(SeatEvent),
  Stop,
}

/// Milliseconds on this machine's wall clock, as the engine's moments are written.
fn epoch_ms() -> f64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .expect("the system clock stands after 1970")
    .as_secs_f64()
    * 1_000.0
}

/// Whether the deploy link the program was started through now leads to another executable.
pub fn release_moved(started_as: &Path, running: &Path) -> bool {
  std::fs::canonicalize(started_as).is_ok_and(|now| now != running)
}

/// The expression document, read whenever the saves stream names a version not read yet.
async fn saves(server: FaceServer, mut backoff: Backoff, tell: UnboundedSender<Event>) {
  let mut read: Option<f64> = None;
  let mut opened = false;
  loop {
    match server.saves().await {
      Ok(mut events) => {
        if opened {
          let _ = tell.send(Event::SavesAgain);
        }
        opened = true;
        backoff.reset();
        while let Some(event) = events.next_within(SILENCE).await {
          if event.event.as_deref() != Some("faces") {
            continue;
          }
          let named = event.data.as_deref().and_then(|data| serde_json::from_str::<Value>(data).ok());
          let Some(version) = named.and_then(|named| named["savedAt"].as_f64()) else { continue };
          if read == Some(version) {
            continue;
          }
          match server.document().await {
            Ok(document) => {
              read = document["savedAt"].as_f64();
              let _ = tell.send(Event::Document(document));
            }
            Err(fault) => say(&format!("the document: {fault}")),
          }
        }
      }
      Err(fault) => say(&format!("the saves stream: {fault}")),
    }
    sleep(backoff.next_wait()).await;
  }
}

/// What stands of the live talks, read once the stream is open so nothing between is missed.
async fn talks_standing(engine: &SpeechEngine) -> Result<Standing, String> {
  let read = match engine.live_talks().await {
    Ok(answer) => standing(&answer).ok_or_else(|| "the answer does not read".to_owned()),
    Err(fault) => Err(fault.to_string()),
  };
  read.map_err(|fault| format!("the live talks: {fault}"))
}

/// The speech engine's event stream, resumed from its cursor: the summaries of the rooms the settings name, or
/// of every room where they name none, every room's speeches, and every stop. The slot is read before each opening,
/// and nothing is asked or said while nothing fills it.
async fn listen(
  slot: SpeechSlot,
  rooms: Vec<i64>,
  pace: Duration,
  mut backoff: Backoff,
  heard_from: watch::Sender<Option<SpeechEngine>>,
  tell: UnboundedSender<Event>,
) {
  let mut cursor = Cursor::default();
  let mut at = None;
  let mut told: Option<String> = None;
  loop {
    let fault = match slot.engine().await {
      Ok(None) => {
        sleep(pace).await;
        continue;
      }
      Ok(Some(engine)) => {
        if at.as_ref() != Some(&engine.address) {
          cursor = Cursor::default();
          at = Some(engine.address.clone());
        }
        match engine.events(&cursor.query()).await {
          // The stream is taken only with what stands read beside it; else it is opened again.
          Ok(mut events) => match talks_standing(&engine).await {
            Err(fault) => Some(fault),
            Ok(standing) => {
              told = None;
              backoff.reset();
              let since = standing.at;
              heard_from.send_replace(Some(engine));
              let _ = tell.send(Event::Heard(Heard::Standing(standing)));
              while let Some(event) = events.next_within(ENGINE_SILENCE).await {
                cursor.on_id(event.id.as_deref());
                if superseded(event.event.as_deref(), event.data.as_deref(), since) {
                  continue;
                }
                let news = heard(event.event.as_deref(), event.data.as_deref());
                if let Some(line) = news.complaint() {
                  say(&line);
                }
                if let Heard::Briefing(briefing) = &news
                  && !briefing.heard_from(&rooms)
                {
                  continue;
                }
                let _ = tell.send(Event::Heard(news));
              }
              let _ = tell.send(Event::Heard(Heard::Lost));
              None
            }
          },
          Err(Unasked::Fault(Fault::Status(hyper::StatusCode::GONE))) => {
            say(
              "the speech engine keeps the events past the cursor no longer; reading on from the live ones",
            );
            cursor.gone();
            None
          }
          Err(fault) => Some(fault.to_string()),
        }
      }
      Err(why) => Some(why),
    };
    // The same fault said once while it lasts, however often it is tried again.
    if let Some(fault) = fault {
      let line = format!("the speech engine's events: {fault}");
      if told.as_deref() != Some(line.as_str()) {
        say(&line);
        told = Some(line);
      }
    }
    sleep(backoff.next_wait()).await;
  }
}

/// A briefing's sound fetched, decoded and its device opened, off the loop, after `delay`.
async fn ready(
  engine: SpeechEngine,
  setting: SoundSetting,
  id: u64,
  briefing: i64,
  delay: Duration,
  tell: UnboundedSender<Event>,
) {
  sleep(delay).await;
  let made = async {
    let bytes = engine.sound(briefing).await.map_err(|fault| fault.to_string())?;
    tokio::task::spawn_blocking(move || {
      let sound = sound::decode(bytes.to_vec())?;
      let pcm = match &setting {
        SoundSetting::Off => None,
        SoundSetting::Device(name) => Pcm::open(name, sound.channels, sound.rate)
          .inspect_err(|fault| say(&format!("{fault}; the briefing is spoken in silence")))
          .ok(),
      };
      Ok::<_, String>((sound, pcm))
    })
    .await
    .map_err(|fault| fault.to_string())?
  };
  let _ = tell.send(match made.await {
    Ok((sound, pcm)) => Event::Ready { id, sound, pcm },
    Err(fault) => Event::Ended {
      id,
      fault: Some(format!("the briefing's sound: {fault}")),
    },
  });
}

/// The fetches of the talks' lines the face wants: one begun for each line newly wanted, and let go once it
/// is not.
fn fetch_lines(
  fetches: &mut HashMap<i64, AbortHandle>,
  wanted: &[i64],
  engine: &watch::Receiver<Option<SpeechEngine>>,
  first_retry: Duration,
  tell: &UnboundedSender<Event>,
) {
  fetches.retain(|id, fetch| {
    let keep = wanted.contains(id);
    if !keep {
      fetch.abort();
    }
    keep
  });
  let Some(engine) = engine.borrow().clone() else { return };
  for &id in wanted {
    fetches.entry(id).or_insert_with(|| {
      let tell = tell.clone();
      let told = move |from, heard| {
        let _ = tell.send(Event::LineHeard { id, from, heard });
      };
      tokio::spawn(hear_line(engine.clone(), id, first_retry, told)).abort_handle()
    });
  }
}

/// What the engine's stream says, told to the face; the play it starts, and how long to wait before it.
fn news(face: &mut Face, heard: Heard, now: Instant) -> (Option<u64>, Duration) {
  match heard {
    Heard::Briefing(briefing) => return (face.briefing(briefing, epoch_ms()), Duration::ZERO),
    Heard::Stopped { chat_id, at } => return (face.silence(chat_id, at, epoch_ms(), now), BREATH),
    Heard::Sounding(line) => face.sounding(line),
    Heard::Placed(placed) => face.placed(placed, epoch_ms(), now),
    Heard::Withdrawn(id) => face.withdrawn(id),
    Heard::Opened(talk) => face.talk_opened(talk, epoch_ms(), now),
    Heard::Closed { talk, at } => face.talk_closed(&talk, at, now),
    Heard::Standing(standing) => face.standing(standing, epoch_ms(), now),
    Heard::Lost => face.lost(now),
    Heard::Other | Heard::Refused(_) => {}
  }
  (None, Duration::ZERO)
}

/// The panel as it stands: the card while the seat lends it, and the panel set up on it.
struct Shown {
  card: Option<Card>,
  panel: Option<Panel>,
  retry: Option<Instant>,
  backoff: Backoff,
}

impl Shown {
  /// Sets the panel up on the card held, or says why not and when to try again.
  fn set_up(&mut self, config: &Config) {
    let Some(card) = &self.card else { return };
    let copy = match card.try_clone() {
      Ok(copy) => copy,
      Err(fault) => return say(&format!("{}: {fault}", card.path().display())),
    };
    match Panel::new(copy, config.connector.as_deref(), config.mode) {
      Ok(panel) => {
        say(&format!("showing on {}", panel.name()));
        self.panel = Some(panel);
        self.retry = None;
        self.backoff.reset();
      }
      Err(fault) => {
        let path = card.path().display().to_string();
        self
          .failed(|wait| format!("the panel on {path}: {fault}; nothing is drawn; trying again in {wait}"));
      }
    }
  }

  /// Lets the panel go after it failed, saying so with the wait before it is set up again.
  fn failed(&mut self, line: impl FnOnce(String) -> String) {
    let wait = self.backoff.next_wait();
    say(&line(seconds(wait)));
    self.panel = None;
    self.retry = Some(Instant::now() + wait);
  }
}

/// Starts the tasks that tell the loop: the face server's saves, the speech engine's events where an account
/// service is named, the gaze socket, the seat's cards where the panel is drawn on, and the stop.
fn hear(
  config: &Config,
  speech: Option<(SpeechSlot, watch::Sender<Option<SpeechEngine>>)>,
  seat: Option<Seat>,
  stop: impl Future<Output = ()> + Send + 'static,
  tell: &UnboundedSender<Event>,
) {
  let server = FaceServer::new(&config.face_url);
  tokio::spawn(saves(server, Backoff::new(config.first_retry), tell.clone()));
  if let Some((slot, heard_from)) = speech {
    tokio::spawn(listen(
      slot,
      config.rooms.clone(),
      config.slot_pace,
      Backoff::new(config.first_retry),
      heard_from,
      tell.clone(),
    ));
  }
  match gaze::listen(&config.gaze) {
    Ok(listener) => {
      let (points, mut point_rx) = mpsc::unbounded_channel();
      tokio::spawn(gaze::serve(listener, points));
      let tell = tell.clone();
      tokio::spawn(async move {
        while let Some(point) = point_rx.recv().await {
          let _ = tell.send(Event::Gaze(point));
        }
      });
    }
    Err(fault) => say(&format!("the gaze socket {}: {fault}", config.gaze.display())),
  }
  if let Some(seat) = seat {
    let (cards, mut card_rx) = mpsc::unbounded_channel();
    tokio::spawn(seat.hold(config.card.clone(), config.first_retry, cards));
    let tell = tell.clone();
    tokio::spawn(async move {
      while let Some(event) = card_rx.recv().await {
        let _ = tell.send(Event::Seat(event));
      }
    });
  }
  let tell = tell.clone();
  tokio::spawn(async move {
    stop.await;
    let _ = tell.send(Event::Stop);
  });
}

/// Speaks a briefing whose sound stands ready, if the face still waits for it, telling the loop when it
/// ends: aloud where a device is open, else for as long as the sound lasts.
fn speak(
  face: &mut Face,
  id: u64,
  sound: Sound,
  pcm: Option<Pcm>,
  now: Instant,
  tell: &UnboundedSender<Event>,
) {
  let latency = pcm.as_ref().map_or(0.0, |pcm| pcm.buffer() as f64 / f64::from(pcm.rate()));
  let Some(target) = face.speak(id, sound.heard.clone(), latency, now) else { return };
  let tell = tell.clone();
  match pcm {
    Some(pcm) => {
      let playing = playback::play(pcm, sound, target, move |result| {
        let _ = tell.send(Event::Ended {
          id,
          fault: result.err(),
        });
      });
      face.playing(id, playing);
    }
    None => {
      let until = target + Duration::from_secs_f64(sound.seconds());
      tokio::spawn(async move {
        sleep_until(until.into()).await;
        let _ = tell.send(Event::Ended { id, fault: None });
      });
    }
  }
}

/// The drawings as they go out: the picture they are painted on, the last one that went out and how many
/// were written as files.
struct Picture {
  canvas: Canvas,
  drawn: Option<Drawing>,
  written: u64,
}

impl Picture {
  /// Puts a drawing that differs from the last one into the folder or on the panel.
  async fn put(&mut self, drawing: Drawing, output: &Output, shown: &mut Shown) -> Result<(), String> {
    if self.drawn.as_ref() == Some(&drawing) {
      return Ok(());
    }
    match output {
      Output::Frames(folder) => {
        self.canvas.draw(&drawing);
        self.written += 1;
        let path = folder.join(format!("frame-{:06}.png", self.written));
        if let Err(fault) = self.canvas.pixmap().save_png(&path) {
          say(&format!("{}: {fault}", path.display()));
        }
        self.drawn = Some(drawing);
      }
      Output::Panel => {
        let Some(panel) = shown.panel.as_mut() else { return Ok(()) };
        let (width, height) = panel.size();
        if self.canvas.pixmap().width() != width || self.canvas.pixmap().height() != height {
          self.canvas = Canvas::new(width, height).ok_or("no picture of the panel's size")?;
        }
        self.canvas.draw(&drawing);
        match panel.show(self.canvas.pixmap()).await {
          Ok(()) => self.drawn = Some(drawing),
          Err(fault) => shown
            .failed(|wait| format!("the panel: {fault}; nothing is drawn; setting it up again in {wait}")),
        }
      }
    }
    Ok(())
  }
}

/// Runs the displayer for as long as the machine does, until SIGTERM or an interrupt.
pub async fn run(config: Config, output: Output) -> Result<(), String> {
  let mut terminate = signal(SignalKind::terminate()).map_err(|fault| fault.to_string())?;
  let mut interrupt = signal(SignalKind::interrupt()).map_err(|fault| fault.to_string())?;
  let stop = async move {
    tokio::select! {
      _ = terminate.recv() => {}
      _ = interrupt.recv() => {}
    }
  };
  display(config, output, stop).await
}

/// Runs the displayer until `stop` ends, when it gives the seat back and ends the process.
pub async fn display(
  config: Config,
  output: Output,
  stop: impl Future<Output = ()> + Send + 'static,
) -> Result<(), String> {
  let started_as = std::env::args_os().next().map(PathBuf::from).ok_or("no program path")?;
  let running = std::env::current_exe().map_err(|fault| format!("the program's own path: {fault}"))?;
  let slot = match &config.shared {
    Some(shared) => SpeechSlot::of_machine(shared, config.slot_pace).unwrap_or_else(|why| {
      say(&format!("no briefing is heard: {why}"));
      None
    }),
    None => None,
  };
  let (heard_from, engine) = watch::channel(None);
  let (tell, mut heard_rx) = mpsc::unbounded_channel::<Event>();
  let seat = Seat::default();
  let held = matches!(output, Output::Panel).then(|| seat.clone());
  hear(&config, slot.map(|slot| (slot, heard_from)), held, stop, &tell);

  // The sound of the play the face answers, made ready once the breath before it is taken.
  let start = |play: Option<u64>, face: &Face, delay: Duration| {
    // The sound is asked of the engine that told the briefing.
    let (Some(engine), Some(id)) = (engine.borrow().clone(), play) else { return };
    let Some(briefing) = face.briefing_of(id) else { return };
    tokio::spawn(ready(engine, config.sound.clone(), id, briefing.id, delay, tell.clone()));
  };

  let seed = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .expect("the system clock stands after 1970")
    .as_nanos() as u64;
  let mut face = Face::new(seed, Instant::now(), config.agent.clone());
  let mut shown = Shown {
    card: None,
    panel: None,
    retry: None,
    backoff: Backoff::new(config.first_retry),
  };
  let (width, height) = FRAMES_SIZE;
  let mut picture = Picture {
    canvas: Canvas::new(width, height).ok_or("no picture of the panel's size")?,
    drawn: None,
    written: 0,
  };

  let mut fetches = HashMap::new();

  loop {
    let wake = [face.next_change(Instant::now()), shown.retry].into_iter().flatten().min();
    let event = tokio::select! {
      event = heard_rx.recv() => event,
      () = async { if let Some(wake) = wake { sleep_until(wake.into()).await } else { std::future::pending().await } } => None,
    };
    let now = Instant::now();
    match event {
      Some(Event::Document(document)) => {
        if let Err(fault) = face.document(&document) {
          say(&format!("a document the check refuses is left: {fault}"));
        }
      }
      Some(Event::SavesAgain) => {
        if release_moved(&started_as, &running) {
          say("a new release stands; ending so the service starts it");
          std::process::exit(0);
        }
      }
      Some(Event::Heard(heard)) => {
        let (play, delay) = news(&mut face, heard, now);
        start(play, &face, delay);
      }
      Some(Event::LineHeard { id, from, heard }) => face.line_heard(id, from, heard, now),
      Some(Event::Ready { id, sound, pcm }) => speak(&mut face, id, sound, pcm, now, &tell),
      Some(Event::Ended { id, fault }) => {
        if let Some(fault) = fault {
          say(&format!("the sound: {fault}"));
        }
        let play = face.ended(id, now);
        start(play, &face, BREATH);
      }
      Some(Event::Gaze(point)) => face.gaze(point, now),
      Some(Event::Seat(SeatEvent::Card(card))) => {
        shown.panel = None;
        shown.card = Some(card);
        shown.set_up(&config);
        picture.drawn = None;
      }
      Some(Event::Seat(SeatEvent::Lost)) => {
        shown.panel = None;
        shown.card = None;
        shown.retry = None;
        picture.drawn = None;
      }
      Some(Event::Stop) => {
        say("stopping");
        seat.give_back();
        std::process::exit(0);
      }
      None => {
        if shown.retry.is_some_and(|retry| retry <= now) {
          shown.retry = None;
          shown.set_up(&config);
        }
      }
    }

    fetch_lines(&mut fetches, &face.wanted(), &engine, config.first_retry, &tell);
    let drawing = face.drawing(Instant::now());
    picture.put(drawing, &output, &mut shown).await?;
  }
}
