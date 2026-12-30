//! The displayer's settings (docs/face.md, 「Its settings」), read once from its environment, each with
//! the default a machine needs when it names none.

use std::path::PathBuf;
use std::time::Duration;

/// Where the face server answers, its base path included.
const FACE_URL: &str = "http://127.0.0.1:3217/bmo-face";
/// The data root under the home folder when none is named: beside BMO's other units' data.
const DATA_UNDER_HOME: &str = ".local/share/bmo/data/face-displayer";
/// BMO's shared data root under the home folder when `BMO_DATA_DIR` names none.
const SHARED_UNDER_HOME: &str = ".local/share/bmo/data";
/// How often the speech slot is read again where the settings name no other pace.
const SLOT_PACE: Duration = Duration::from_secs(60);
/// The gaze socket's file name, in the runtime folder or else the data root.
const GAZE_SOCKET: &str = "bmo-face-gaze.sock";
const DATA_GAZE_SOCKET: &str = "gaze.sock";
/// The first of the growing waits between tries.
const FIRST_RETRY: Duration = Duration::from_secs(1);

/// Where the sound of a briefing goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
  /// Nothing is heard; the mouth moves from the decoded sound alone.
  Off,
  /// An ALSA PCM, by name.
  Device(String),
}

impl Sound {
  fn named(setting: Option<String>) -> Sound {
    match setting.as_deref().map(str::trim) {
      Some("off") => Sound::Off,
      Some(name) if !name.is_empty() => Sound::Device(name.to_owned()),
      _ => Sound::Device("default".to_owned()),
    }
  }
}

/// A mode asked for by its size, and its refresh where it matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeWish {
  pub width: u16,
  pub height: u16,
  pub refresh: Option<u32>,
}

impl ModeWish {
  /// `<width>x<height>` or `<width>x<height>@<hz>`.
  pub fn parse(text: &str) -> Option<ModeWish> {
    let (size, refresh) = match text.split_once('@') {
      Some((size, refresh)) => (size, Some(refresh.trim().parse().ok()?)),
      None => (text, None),
    };
    let (width, height) = size.trim().split_once('x')?;
    Some(ModeWish {
      width: width.parse().ok()?,
      height: height.parse().ok()?,
      refresh,
    })
  }
}

/// Everything the displayer is set to.
#[derive(Clone, Debug)]
pub struct Config {
  /// The face server's address with its base path, without a trailing slash.
  pub face_url: String,
  /// The data root that names the account service and holds the face's key; none hears no briefing.
  pub shared: Option<PathBuf>,
  /// How often the speech slot is read again.
  pub slot_pace: Duration,
  /// The rooms whose summaries are spoken, every room's where none is named; a speech is spoken from every
  /// room.
  pub rooms: Vec<i64>,
  /// The agent whose face this is, whose lines alone move it; every agent's where none is named.
  pub agent: Option<String>,
  pub card: Option<PathBuf>,
  pub connector: Option<String>,
  pub mode: Option<ModeWish>,
  pub sound: Sound,
  pub gaze: PathBuf,
  pub first_retry: Duration,
}

impl Config {
  /// The settings this process was started with.
  pub fn from_env() -> Result<Config, String> {
    Config::from_lookup(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
  }

  /// The settings a lookup answers, as the environment would.
  pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
    let home = lookup("HOME").map(PathBuf::from);
    let shared = lookup("BMO_DATA_DIR")
      .map(PathBuf::from)
      .or_else(|| home.as_ref().map(|home| home.join(SHARED_UNDER_HOME)));
    let data = match lookup("BMO_FACE_DISPLAYER_DATA") {
      Some(data) => PathBuf::from(data),
      None => home.ok_or("neither BMO_FACE_DISPLAYER_DATA nor HOME is set")?.join(DATA_UNDER_HOME),
    };
    let mode = match lookup("BMO_FACE_DISPLAYER_MODE") {
      Some(mode) => Some(
        ModeWish::parse(&mode)
          .ok_or_else(|| format!("BMO_FACE_DISPLAYER_MODE is not <width>x<height>[@<hz>]: {mode}"))?,
      ),
      None => None,
    };
    let gaze = match (lookup("BMO_FACE_DISPLAYER_GAZE"), lookup("XDG_RUNTIME_DIR")) {
      (Some(path), _) => PathBuf::from(path),
      (None, Some(runtime)) => PathBuf::from(runtime).join(GAZE_SOCKET),
      (None, None) => data.join(DATA_GAZE_SOCKET),
    };
    let rooms = match lookup("BMO_FACE_DISPLAYER_ROOMS") {
      Some(rooms) => rooms
        .split(',')
        .map(str::trim)
        .filter(|room| !room.is_empty())
        .map(|room| room.parse::<i64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| format!("BMO_FACE_DISPLAYER_ROOMS is not a list of room numbers: {rooms}"))?,
      None => Vec::new(),
    };
    let millis = |name: &str, unnamed: Duration| match lookup(name) {
      Some(ms) => ms
        .parse()
        .map(Duration::from_millis)
        .map_err(|_| format!("{name} is not a count of milliseconds: {ms}")),
      None => Ok(unnamed),
    };
    let first_retry = millis("BMO_FACE_DISPLAYER_RETRY_MS", FIRST_RETRY)?;
    let slot_pace = millis("BMO_FACE_DISPLAYER_SLOT_MS", SLOT_PACE)?;
    Ok(Config {
      face_url: lookup("BMO_FACE_URL")
        .unwrap_or_else(|| FACE_URL.to_owned())
        .trim_end_matches('/')
        .to_owned(),
      shared,
      slot_pace,
      rooms,
      agent: lookup("BMO_FACE_DISPLAYER_AGENT")
        .map(|agent| agent.trim().to_owned())
        .filter(|agent| !agent.is_empty()),
      card: lookup("BMO_FACE_DISPLAYER_CARD").map(PathBuf::from),
      connector: lookup("BMO_FACE_DISPLAYER_CONNECTOR"),
      mode,
      sound: Sound::named(lookup("BMO_FACE_DISPLAYER_SOUND")),
      gaze,
      first_retry,
    })
  }
}
