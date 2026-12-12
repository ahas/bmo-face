//! The voice engine as the displayer calls it (docs/face.md, 「What it hears」; bmo-voice's
//! `docs/boundary-api.md`, 「Events」 and 「Briefings」): its one event stream and a briefing's sound, each
//! under the face's key, else with the engine's bearer token, both read afresh from their files on every call.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hyper::body::Bytes;

use crate::http::{Events, Fault, Service};
use crate::journal::say;

/// Where the face's key stands, beside the engine's token file.
const KEY_FILE: &str = "identity/face.token";

/// The voice engine at its address, with the file its token stands in.
#[derive(Clone)]
pub struct VoiceEngine {
  service: Service,
  token_file: Option<PathBuf>,
  refused_said: Arc<AtomicBool>,
}

/// Why the engine could not be asked.
#[derive(Debug)]
pub enum Unasked {
  /// No token file is named, or the one named holds nothing.
  NoToken,
  /// The token file did not read.
  Unreadable(io::Error),
  /// The engine was asked and the call came to nothing.
  Fault(Fault),
}

impl std::fmt::Display for Unasked {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Unasked::NoToken => write!(formatter, "no token: the token file is not named or holds nothing"),
      Unasked::Unreadable(fault) => write!(formatter, "the token file: {fault}"),
      Unasked::Fault(fault) => fault.fmt(formatter),
    }
  }
}

impl From<Fault> for Unasked {
  fn from(fault: Fault) -> Unasked {
    Unasked::Fault(fault)
  }
}

/// The token a file holds, its surrounding blanks left out; none where it holds nothing.
fn token_in(path: &Path) -> Result<String, Unasked> {
  let text = std::fs::read_to_string(path).map_err(Unasked::Unreadable)?;
  Some(text.trim().to_owned()).filter(|token| !token.is_empty()).ok_or(Unasked::NoToken)
}

impl VoiceEngine {
  /// The engine at `base`, its token in `token_file`.
  pub fn new(base: &str, token_file: Option<&Path>) -> VoiceEngine {
    VoiceEngine {
      service: Service::new(base),
      token_file: token_file.map(Path::to_owned),
      refused_said: Arc::default(),
    }
  }

  fn token(&self) -> Result<String, Unasked> {
    token_in(self.token_file.as_deref().ok_or(Unasked::NoToken)?)
  }

  fn key(&self) -> Option<String> {
    token_in(&self.token_file.as_deref()?.parent()?.join(KEY_FILE)).ok()
  }

  // One call made under the face's key where it stands, and once more with the engine's token, or with
  // nothing where there is none, when the engine refuses the key; with no key, under the token.
  async fn asked<T, F: Future<Output = Result<T, Fault>>>(
    &self,
    call: impl Fn(Service, Option<String>) -> F,
  ) -> Result<T, Unasked> {
    let Some(key) = self.key() else {
      return Ok(call(self.service.clone(), Some(self.token()?)).await?);
    };
    match call(self.service.clone(), Some(key)).await {
      Err(Fault::Refused(_)) => {
        if !self.refused_said.swap(true, Ordering::Relaxed) {
          say("the voice engine refused the face's key; asked again under the engine's token");
        }
        Ok(call(self.service.clone(), self.token().ok()).await?)
      }
      answered => Ok(answered?),
    }
  }

  /// The engine's event stream, from a cursor's query.
  pub async fn events(&self, query: &str) -> Result<Events, Unasked> {
    let path = format!("/events{query}");
    self
      .asked(|service, token| {
        let path = path.clone();
        async move { service.events(&path, token.as_deref()).await }
      })
      .await
  }

  /// A briefing's sound, whole.
  pub async fn sound(&self, briefing: i64) -> Result<Bytes, Unasked> {
    let path = format!("/briefings/{briefing}/sound");
    self
      .asked(|service, token| {
        let path = path.clone();
        async move { service.bytes(&path, token.as_deref()).await }
      })
      .await
  }
}
