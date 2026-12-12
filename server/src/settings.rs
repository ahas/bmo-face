//! The server's settings (docs/face.md, 「The server」): each named by its process's environment, else by
//! the environment file the install writes under the data root, `env/face.env`, read by a dotenv reader.
//! The server, `bmo-face address`, `bmo-face health` and `bmo-face console-reach` read the same two, so a
//! command run outside the unit finds the server where the unit started it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The port the server listens on where neither its environment nor its file names one.
pub const PORT: u16 = 3217;

/// The settings: the process's environment over the file's lines.
#[derive(Clone, Debug, Default)]
pub struct Settings {
  file: HashMap<String, String>,
  environment: HashMap<String, String>,
}

impl Settings {
  /// The settings of this process: its environment, and the file under the data root where it stands.
  pub fn load() -> Result<Self, String> {
    let environment: HashMap<String, String> = std::env::vars().collect();
    let file = environment_file(&environment)?;
    Self::from_parts(environment, &file)
  }

  /// The settings `environment` and the file at `file` give; a file that does not stand gives none, and one
  /// that does not read is refused.
  pub fn from_parts(environment: HashMap<String, String>, file: &Path) -> Result<Self, String> {
    let lines = match dotenvy::from_path_iter(file) {
      Ok(lines) => lines
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(|why| format!("{} does not read: {why}", file.display()))?,
      Err(dotenvy::Error::Io(why)) if why.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
      Err(why) => return Err(format!("{} does not read: {why}", file.display())),
    };
    Ok(Self {
      file: lines,
      environment,
    })
  }

  /// The value a setting is given, an empty one as none.
  pub fn named(&self, variable: &str) -> Option<String> {
    self
      .environment
      .get(variable)
      .or_else(|| self.file.get(variable))
      .filter(|value| !value.is_empty())
      .cloned()
  }

  /// The port the server listens on: `BMO_FACE_PORT`, else [`PORT`]; a value that is no port is refused.
  pub fn port(&self) -> Result<u16, String> {
    match self.named("BMO_FACE_PORT") {
      Some(port) => port.parse().map_err(|_| format!("BMO_FACE_PORT is not a port: {port}")),
      None => Ok(PORT),
    }
  }

  /// The data root `BMO_DATA_DIR` names, else `~/.local/share/bmo/data`.
  pub fn data_root(&self) -> Result<PathBuf, String> {
    data_root_of(&self.environment)
  }

  /// The home folder the defaults stand under, refused where `HOME` is not set.
  pub fn home(&self) -> Result<PathBuf, String> {
    home_of(&self.environment)
  }
}

fn home_of(environment: &HashMap<String, String>) -> Result<PathBuf, String> {
  environment
    .get("HOME")
    .filter(|home| !home.is_empty())
    .map(PathBuf::from)
    .ok_or_else(|| "HOME is not set".to_owned())
}

/// The data root: what `BMO_DATA_DIR` names, else `~/.local/share/bmo/data`; refused where neither
/// `BMO_DATA_DIR` nor `HOME` is set.
fn data_root_of(environment: &HashMap<String, String>) -> Result<PathBuf, String> {
  match environment.get("BMO_DATA_DIR").filter(|named| !named.is_empty()) {
    Some(named) => Ok(PathBuf::from(named)),
    None => home_of(environment)
      .map(|home| home.join(".local/share/bmo/data"))
      .map_err(|_| "neither BMO_DATA_DIR nor HOME is set".to_owned()),
  }
}

/// The install-written environment file, `env/face.env` under the data root.
fn environment_file(environment: &HashMap<String, String>) -> Result<PathBuf, String> {
  Ok(data_root_of(environment)?.join("env/face.env"))
}
