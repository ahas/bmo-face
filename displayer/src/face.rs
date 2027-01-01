//! The face the displayer holds (docs/face.md, 「What it hears」 and 「Speaking」): the core's scene on the
//! displayer's held clock, told what is heard — the document, the briefings to speak one at a time and
//! the stops that silence them, the live talks and the lines heard on the talking device, where the eyes
//! look — and asked the drawing of the frame standing and when the next may change.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::Instant;

use bmo_face_core::check::check;
use bmo_face_core::clock::{FPS, frame_at, ms_at};
use bmo_face_core::document::Document;
use bmo_face_core::drawing::Drawing;
use bmo_face_core::geometry::Point;
use bmo_face_core::hearing::Heard;
use bmo_face_core::scene::Scene;
use bmo_face_core::talk::{LEAD, Speech};
use serde_json::Value;

use crate::journal::say;
use crate::listener::{Briefing, FRESH_MS, Phase, Placed, Showing, Standing, Talk, TalkLine, is_fresh};
use crate::playback::Playing;

/// How many frames the first drawing of a briefing waits after its sound is ready, so its own frame
/// is not already past.
const SETTLE_FRAMES: i64 = 1;
/// How long after a talk closes a briefing still passes unplayed, in milliseconds.
const TALK_HOLD_MS: f64 = 5_000.0;

/// A talk's line as it is followed: never played here, its mouth moved by what the talking device sounds.
struct Line {
  face: Showing,
  /// What the face hears of its sound, as far as it has come.
  heard: Vec<Heard>,
  place: Option<Place>,
  /// No more of its sound is to be had.
  withdrawn: bool,
  /// Whether the journal has said it is followed.
  said: bool,
}

/// Where a line was last said to be heard, on the held clock.
struct Place {
  phase: Phase,
  /// When its first sample was at the ear.
  start_ms: f64,
  /// When the place told was at the ear.
  told_ms: f64,
}

/// A briefing being made ready or spoken.
struct Speaking {
  id: u64,
  briefing: Briefing,
  /// The frame its first sample is heard at, once it is ready and where the face moves with it.
  start: Option<i64>,
  playing: Option<Playing>,
}

pub struct Face {
  scene: Scene,
  /// The agent whose face this is; every agent's where none is named.
  agent: Option<String>,
  clock: crate::clock::HeldClock,
  /// The version of the document drawn; none while it is the core's default.
  saved_at: Option<f64>,
  /// The briefings already taken, by their ids, with when each ended, kept while one could still be fresh.
  heard: HashMap<i64, f64>,
  speaking: Option<Speaking>,
  /// The briefings taken while another spoke, in the order they came.
  waiting: VecDeque<Briefing>,
  /// The latest stop of every room's briefings, and of each room's, on the engine's clock: a briefing
  /// that ended at or before the stop covering its room is never spoken.
  every_room_stopped: f64,
  room_stopped: HashMap<i64, f64>,
  plays: u64,
  /// The talks of the face's agent that stand.
  talks: HashSet<(String, Option<i64>)>,
  /// When the last of them closed, on the engine's clock.
  talk_closed: f64,
  /// The lines of those talks, by their briefings' ids.
  lines: BTreeMap<i64, Line>,
  /// The line the mouth moves with.
  followed: Option<i64>,
}

impl Face {
  /// The face of `agent` drawn from the core's default document, its chance drawn from `seed`, counted from
  /// `origin`.
  pub fn new(seed: u64, origin: Instant, agent: Option<String>) -> Face {
    let mut clock = crate::clock::HeldClock::new(origin);
    let frame = clock.frame(origin);
    Face {
      scene: Scene::new(bmo_face_core::default::document(), seed, frame),
      agent,
      clock,
      saved_at: None,
      heard: HashMap::new(),
      speaking: None,
      waiting: VecDeque::new(),
      every_room_stopped: f64::NEG_INFINITY,
      room_stopped: HashMap::new(),
      plays: 0,
      talks: HashSet::new(),
      talk_closed: f64::NEG_INFINITY,
      lines: BTreeMap::new(),
      followed: None,
    }
  }

  /// The version drawn, as the saves stream names it.
  pub fn saved_at(&self) -> Option<f64> {
    self.saved_at
  }

  /// A document the server answered: drawn at once where the core's check passes it and it names its
  /// version, and left where it does not, the one drawn staying, with the reason.
  pub fn document(&mut self, value: &Value) -> Result<(), String> {
    let saved_at = value["savedAt"].as_f64().ok_or("the document names no version")?;
    let document: Document = check(value).map_err(|refusal| refusal.describe())?;
    self.scene.set_document(document);
    self.saved_at = Some(saved_at);
    Ok(())
  }

  /// A briefing heard when this machine's clock read `now`, in milliseconds: the play it starts now, where
  /// it is fresh, not heard before and not stopped, and nothing else speaks. One heard while another
  /// speaks waits behind it.
  pub fn briefing(&mut self, briefing: Briefing, now: f64) -> Option<u64> {
    if self.heard.contains_key(&briefing.id) || !is_fresh(briefing.ended_at, now) || self.stopped(&briefing)
    {
      return None;
    }
    self.heard.retain(|_, ended_at| is_fresh(*ended_at, now));
    self.heard.insert(briefing.id, briefing.ended_at);
    if self.talking() || briefing.ended_at <= self.talk_closed + TALK_HOLD_MS {
      return None;
    }
    self.waiting.push_back(briefing);
    self.next()
  }

  /// Whether a talk of the face's agent stands or a line of one is heard, which nothing else speaks over.
  fn talking(&self) -> bool {
    let playing = |id| self.lines.get(id).and_then(|line| line.place.as_ref());
    !self.talks.is_empty()
      || self
        .followed
        .as_ref()
        .and_then(playing)
        .is_some_and(|place| place.phase == Phase::Playing)
  }

  /// Whether what `agent` asked for is the face's own.
  fn own(&self, agent: Option<&str>) -> bool {
    self.agent.is_none() || self.agent.as_deref() == agent
  }

  /// Gives up the briefing speaking and those waiting, for a talk.
  fn give_way(&mut self, at: Instant) {
    self.waiting.clear();
    if self.speaking.is_some() {
      self.stop(at);
    }
  }

  /// A talk's line has its first sound, wanted ahead where one of the face's talks stands.
  pub fn sounding(&mut self, line: TalkLine) {
    if !self.talks.is_empty() {
      self.line(line);
    }
  }

  /// A line of a talk, whose sound is wanted where it is the face's own.
  fn line(&mut self, line: TalkLine) {
    if self.own(line.asked_by.as_deref()) {
      self.lines.entry(line.id).or_insert(Line {
        face: line.face,
        heard: Vec::new(),
        place: None,
        withdrawn: false,
        said: false,
      });
    }
  }

  /// Where a talk's line is heard, told when this machine's clock read `now`.
  pub fn placed(&mut self, placed: Placed, now: f64, at: Instant) {
    let id = placed.line.id;
    if !self.own(placed.line.asked_by.as_deref()) {
      return;
    }
    if placed.phase == Phase::Ended {
      self.drop_line(id, at);
      return;
    }
    self.line(placed.line);
    let told_ms = self.clock.ms_at(at) - (now - placed.placed_at);
    let playing = placed.phase == Phase::Playing;
    if let Some(line) = self.lines.get_mut(&id) {
      line.place = Some(Place {
        phase: placed.phase,
        start_ms: told_ms - placed.place_ms,
        told_ms,
      });
    }
    if playing {
      self.give_way(at);
      self.followed = Some(id);
    }
    if self.followed == Some(id) {
      self.move_with_line(at);
    }
  }

  /// What is heard of a line's sound from its frame `from` on.
  pub fn line_heard(&mut self, id: i64, from: usize, heard: Vec<Heard>, at: Instant) {
    let Some(line) = self.lines.get_mut(&id) else { return };
    line.heard.truncate(from);
    line.heard.extend(heard);
    if self.followed == Some(id) {
      self.move_with_line(at);
    }
  }

  /// No more of a line's sound is to be had: one never placed is forgotten, and one heard goes on being
  /// followed as far as its sound came.
  pub fn withdrawn(&mut self, id: i64) {
    match self.lines.get_mut(&id) {
      Some(line) if line.place.is_some() => line.withdrawn = true,
      _ => {
        self.lines.remove(&id);
      }
    }
  }

  /// The lines whose sound is to be fetched.
  pub fn wanted(&self) -> Vec<i64> {
    self.lines.iter().filter(|(_, line)| !line.withdrawn).map(|(id, _)| *id).collect()
  }

  /// A talk stands, or its agents changed.
  pub fn talk_opened(&mut self, talk: Talk, now: f64, at: Instant) {
    if self.agent.as_ref().is_none_or(|agent| talk.agents.contains(agent)) {
      self.talks.insert(talk.id);
      self.give_way(at);
    } else {
      self.talk_closed(&talk, now, at);
    }
  }

  /// A talk closed at `closed_at` on the engine's clock; with the last of the face's own, its lines go.
  pub fn talk_closed(&mut self, talk: &Talk, closed_at: f64, at: Instant) {
    if self.talks.remove(&talk.id) && self.talks.is_empty() {
      self.talk_closed = self.talk_closed.max(closed_at);
      self.drop_lines(at);
    }
  }

  /// What stood as the engine's stream opened: a talk held that stands no more closed by then.
  pub fn standing(&mut self, standing: Standing, now: f64, at: Instant) {
    for id in self.talks.clone() {
      if !standing.talks.iter().any(|talk| talk.id == id) {
        let talk = Talk {
          id,
          agents: Vec::new(),
        };
        self.talk_closed(&talk, standing.at, at);
      }
    }
    for talk in standing.talks {
      self.talk_opened(talk, standing.at, at);
    }
    for placed in standing.lines {
      self.placed(placed, now, at);
    }
  }

  /// The stream the talks were heard on ended: nothing says any more where a line is heard. The talks are
  /// held until what stands is read again.
  pub fn lost(&mut self, at: Instant) {
    self.drop_lines(at);
  }

  fn drop_lines(&mut self, at: Instant) {
    for id in self.lines.keys().copied().collect::<Vec<_>>() {
      self.drop_line(id, at);
    }
  }

  fn drop_line(&mut self, id: i64, at: Instant) {
    self.lines.remove(&id);
    if self.followed == Some(id) {
      self.followed = None;
      // A briefing speaking past a paused line holds the scene.
      if self.speaking.is_none() {
        let frame = self.clock.frame(at);
        self.scene.stop(frame);
      }
    }
  }

  /// Moves the mouth with the followed line as it now stands.
  fn move_with_line(&mut self, at: Instant) {
    let frame = self.clock.frame(at);
    let Some((id, line)) = self.followed.and_then(|id| Some((id, self.lines.get_mut(&id)?))) else {
      return;
    };
    let Some(place) = &line.place else { return };
    if place.phase != Phase::Playing {
      // A briefing speaking past a paused line holds the scene.
      if self.speaking.is_none() {
        self.scene.stop(frame);
      }
      return;
    }
    if line.heard.is_empty() {
      return;
    }
    let shows = match &line.face {
      Showing::Face(name) => name.clone(),
      Showing::Unknown(_) => self.scene.face_at(frame),
    };
    if !line.said {
      line.said = true;
      let now = self.clock.ms_at(at);
      say(&format!(
        "line {id} followed from {:.2} s, {:.0} ms after it was heard there",
        (now - place.start_ms) / 1_000.0,
        now - place.told_ms
      ));
    }
    let speech = Speech {
      heard: line.heard.clone(),
      cues: Vec::new(),
    };
    self.scene.follow(&speech, &shows, frame_at(place.start_ms));
  }

  /// Whether a stop of its room or of every room came at or after the briefing ended.
  fn stopped(&self, briefing: &Briefing) -> bool {
    let room = self.room_stopped.get(&briefing.chat_id).copied().unwrap_or(f64::NEG_INFINITY);
    briefing.ended_at <= self.every_room_stopped.max(room)
  }

  /// The briefing waiting first, as a play, where nothing speaks.
  fn next(&mut self) -> Option<u64> {
    if self.speaking.is_some() {
      return None;
    }
    let briefing = self.waiting.pop_front()?;
    self.plays += 1;
    self.speaking = Some(Speaking {
      id: self.plays,
      briefing,
      start: None,
      playing: None,
    });
    Some(self.plays)
  }

  /// The briefings waiting behind the one speaking, by their ids, in the order they will be spoken.
  pub fn waiting(&self) -> Vec<i64> {
    self.waiting.iter().map(|briefing| briefing.id).collect()
  }

  /// The briefing a play is of, while it is still the one to speak.
  pub fn briefing_of(&self, id: u64) -> Option<&Briefing> {
    self
      .speaking
      .as_ref()
      .filter(|speaking| speaking.id == id)
      .map(|speaking| &speaking.briefing)
  }

  /// A play's sound is ready, its device `latency` seconds behind: the moment its first sample must be heard
  /// is answered, and the scene is told to speak it where the face's agent asked for it; another's line is
  /// heard with the face as it stands. Nothing where the play was given up.
  pub fn speak(&mut self, id: u64, heard: Vec<Heard>, latency: f64, at: Instant) -> Option<Instant> {
    let speaking = self.speaking.as_mut().filter(|speaking| speaking.id == id)?;
    let now = self.clock.frame(at);
    let start = (now + SETTLE_FRAMES + LEAD).max(now + SETTLE_FRAMES + (latency * FPS).ceil() as i64);
    if self.agent.is_none() || self.agent == speaking.briefing.asked_by {
      let speech = Speech {
        heard,
        cues: Vec::new(),
      };
      let shows = match &speaking.briefing.face {
        Showing::Face(name) => name.clone(),
        Showing::Unknown(_) => self.scene.face_at(start),
      };
      self.scene.speak(&speech, &shows, Vec::new(), start);
      speaking.start = Some(start);
    }
    Some(self.clock.instant_of(start))
  }

  /// The hand a play's sound is held by, once it plays.
  pub fn playing(&mut self, id: u64, playing: Playing) {
    match self.speaking.as_mut().filter(|speaking| speaking.id == id) {
      Some(speaking) => speaking.playing = Some(playing),
      None => playing.stop(),
    }
  }

  /// A play ended: its sound ran out, failed or was stopped. Answers the play that follows it.
  pub fn ended(&mut self, id: u64, at: Instant) -> Option<u64> {
    if self.speaking.as_ref().is_some_and(|speaking| speaking.id == id) {
      self.stop(at);
    }
    self.next()
  }

  /// The engine stopped the briefings of a room, or of every room where none is named, at `stopped_at` on
  /// its clock, heard when this machine's clock read `now`: the one of that room speaking stops, those of
  /// it waiting go, and none of it that ended at or before the stop is spoken afterwards. Answers the play
  /// that follows.
  pub fn silence(&mut self, chat_id: Option<i64>, stopped_at: f64, now: f64, at: Instant) -> Option<u64> {
    match chat_id {
      None => self.every_room_stopped = self.every_room_stopped.max(stopped_at),
      Some(room) => {
        let known = self.room_stopped.entry(room).or_insert(f64::NEG_INFINITY);
        *known = known.max(stopped_at);
      }
    }
    // A stop older than a briefing can be and still play reaches nothing more.
    self.room_stopped.retain(|_, stopped_at| now - *stopped_at <= FRESH_MS);
    let reaches = |briefing: &Briefing| chat_id.is_none_or(|room| room == briefing.chat_id);
    self.waiting.retain(|briefing| !reaches(briefing));
    if self.speaking.as_ref().is_some_and(|speaking| reaches(&speaking.briefing)) {
      self.stop(at);
    }
    self.next()
  }

  /// Stops what speaks, the sound with it.
  fn stop(&mut self, at: Instant) {
    if let Some(speaking) = self.speaking.take() {
      if let Some(playing) = speaking.playing {
        playing.stop();
      }
      let frame = self.clock.frame(at);
      self.scene.stop(frame);
    }
  }

  /// Where the eyes look from now on.
  pub fn gaze(&mut self, gaze: Point, at: Instant) {
    let frame = self.clock.frame(at);
    self.scene.gaze(gaze, frame);
  }

  /// The frame clock moved to where the sound being heard says it stands.
  fn sync(&mut self) {
    let Some(speaking) = &self.speaking else { return };
    if let (Some(start), Some(heard)) = (speaking.start, speaking.playing.as_ref().and_then(Playing::heard))
    {
      self.clock.follow(heard.at, ms_at(start) + heard.seconds * 1_000.0);
    }
  }

  /// The drawing standing at an instant.
  pub fn drawing(&mut self, at: Instant) -> Drawing {
    self.sync();
    let frame = self.clock.frame(at);
    self.scene.drawing(frame)
  }

  /// The name of the face standing at an instant.
  pub fn face_at(&mut self, at: Instant) -> String {
    let frame = self.clock.frame(at);
    self.scene.face_at(frame)
  }

  /// When the drawing may next change after an instant; none until something is heard.
  pub fn next_change(&mut self, at: Instant) -> Option<Instant> {
    self.sync();
    let frame = self.clock.frame(at);
    self.scene.next_change(frame).map(|next| self.clock.instant_of(next))
  }
}
