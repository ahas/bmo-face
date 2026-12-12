//! The console screen's side of the server (docs/face.md, 「The console screen」): the console face
//! bmo-chat's `bmo-console-face` serves from this repository's declaration and built bundle, and the
//! console's credential the screens' calls take, checked by that crate, which takes the console under a key of
//! its own too where the account service answers for it.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use axum::Router;
use axum::http::{HeaderMap, Method};
use bmo_console_face::{
  BundleFolder, CONSOLE_MANIFEST_ROUTE, Call, ConsoleCredential, ConsoleFace, ConsoleFaceError,
};
use headers::authorization::Bearer;
use headers::{Authorization, HeaderMapExt};
use serde_json::Value;

use crate::admission::{Admission, console_need};

/// The manifest's fields the face decides, stated once for the server and the bundle.
const DECLARATION: &str = include_str!("../../console-manifest.json");

/// The bundle build's files in its folder.
const MODULE_FILE: &str = "bundle.js";
const STYLESHEET_FILE: &str = "bundle.css";
const WORDS_FILE: &str = "words.json";

// The console calling under a unit's key: admitted where that unit holds what the method asks.
struct Keyed(Admission);

#[async_trait]
impl bmo_console_face::Console for Keyed {
  async fn admits(&self, key: &str, call: &Call<'_>) -> bool {
    matches!(self.0.holds(key, console_need(call.method)).await, Ok(true))
  }
}

/// Why a call to a console route is not the console's.
#[derive(Debug, PartialEq, Eq)]
pub enum Uncredited {
  /// Neither the console's credential nor a key to ask about.
  Missing,
  /// A key whose unit is unknown or holds no relation on the console's screens.
  Refused,
  /// The account service did not answer about the key.
  Unchecked,
}

pub struct Console {
  /// The console face, where a credential is set and a bundle is built.
  face: Option<ConsoleFace>,
  /// The credential a console calls with; with none, every console route is refused.
  credential: Option<ConsoleCredential>,
  admission: Admission,
  /// The path of the service's API every call the screens make stands under.
  api_prefix: String,
}

impl Console {
  /// The console side of a server reading the bundle `dir` holds, guarded by `token` and by the keys
  /// `admission` answers for. A folder with no module is no bundle built, and stands no face; a bundle the
  /// console face refuses is refused here, so the server does not start on it.
  pub fn new(dir: &Path, token: Option<String>, admission: Admission) -> Result<Console, ConsoleFaceError> {
    let declared: Value = serde_json::from_str(DECLARATION).expect("console-manifest.json is JSON");
    let api_prefix = declared["apiPrefix"]
      .as_str()
      .expect("console-manifest.json names its apiPrefix")
      .trim_end_matches('/')
      .to_owned();
    let credential = token.filter(|token| !token.is_empty()).map(|token| {
      let credential = ConsoleCredential::new(&token);
      if admission.asks_keys() {
        credential.with_console(Arc::new(Keyed(admission.clone())))
      } else {
        credential
      }
    });
    let face = match &credential {
      Some(credential) if dir.join(MODULE_FILE).is_file() => {
        let mut bundle = BundleFolder::new(dir, MODULE_FILE, WORDS_FILE);
        if dir.join(STYLESHEET_FILE).is_file() {
          bundle = bundle.with_stylesheet(STYLESHEET_FILE);
        }
        Some(ConsoleFace::new(DECLARATION, &bundle, credential.clone())?)
      }
      _ => None,
    };
    Ok(Console {
      face,
      credential,
      admission,
      api_prefix,
    })
  }

  /// The route of the screens' one call, the expression document.
  pub fn document_route(&self) -> String {
    format!("{}/faces", self.api_prefix)
  }

  /// Whether a route is one of the console's: the manifest, or anything under the API prefix.
  pub fn owns(&self, route: &str) -> bool {
    let prefix = &self.api_prefix;
    route == CONSOLE_MANIFEST_ROUTE || route == prefix || route.starts_with(&format!("{prefix}/"))
  }

  /// Whether a call is the console's: its credential, as the console face reads it, or a key whose unit holds
  /// what the method asks. With no credential set, no call is.
  pub async fn admit(&self, method: &Method, headers: &HeaderMap) -> Result<(), Uncredited> {
    let Some(credential) = &self.credential else {
      return Err(Uncredited::Missing);
    };
    if credential.carried_by(headers) {
      return Ok(());
    }
    let Some(Authorization(sent)) = headers.typed_get::<Authorization<Bearer>>() else {
      return Err(Uncredited::Missing);
    };
    if !self.admission.asks_keys() {
      return Err(Uncredited::Missing);
    }
    match self.admission.holds(sent.token(), console_need(method)).await {
      Ok(true) => Ok(()),
      Ok(false) => Err(Uncredited::Refused),
      Err(_) => Err(Uncredited::Unchecked),
    }
  }

  /// The console face's routes beside the screens' calls, the face's guard laid over the calls, which holds the
  /// console to the manifest's role and passes any other call on, so each call's own handler refuses it. Where
  /// no face stands, none of them is routed, so the server refuses them as it refuses every console
  /// route then, and no call reaches the document without the role the manifest asks for.
  pub fn routes<S: Clone + Send + Sync + 'static>(&self, screens: Router<S>) -> Router<S> {
    match &self.face {
      Some(face) => face.router().merge(face.guard_screens(screens)),
      None => Router::new(),
    }
  }
}
