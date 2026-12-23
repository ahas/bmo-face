//! Who may use the face beside its console's credential (docs/face.md, 「The server」): the relations its
//! `relations.toml` designs, declared to the account service under the face's own key, the routes they give to
//! everyone and to a signed-in editor, and a unit's key, whose relation the account service answers.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::http::Method;
use bmo_chain::{Chain, Designed, identity_key, opens_to_anyone, read_designed};

use crate::attach;
use crate::settings::Settings;

/// The namespace of the face's objects and of its key.
pub const NAMESPACE: &str = "face";

/// The relations the face's design holds, compiled in.
const RELATIONS: &str = include_str!("../../relations.toml");

// The file under the data root that names the account service where the face's own settings name none.
const ACCOUNT_FILE: &str = "env/web.env";

// How long one call to the account service waits, and how long a declaration waits before it asks again.
const ASK_WAIT: Duration = Duration::from_secs(10);
const DECLARE_PAUSE: Duration = Duration::from_secs(5);

/// What a route asks of the caller: a relation on an object of the face's namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
  pub relation: &'static str,
  pub object: &'static str,
}

/// The screen, the expression document and its saves stream.
pub const SCREEN: Need = Need {
  relation: "viewer",
  object: "face/screen:all",
};

/// The editor's sign-in.
pub const SIGN_IN: Need = Need {
  relation: "editor",
  object: "face/sign-in:root",
};

/// A signed-in editor's save.
pub const DOCUMENT: Need = Need {
  relation: "editor",
  object: "face/document:current",
};

/// What a console route asks: a read the `viewer` relation on the console's screens, any other method `editor`.
pub fn console_need(method: &Method) -> Need {
  let relation = if method == Method::GET || method == Method::HEAD { "viewer" } else { "editor" };
  Need {
    relation,
    object: "face/console:screens",
  }
}

/// The relations of the face's `relations.toml`.
pub fn designed() -> Result<Vec<Designed>, String> {
  read_designed(RELATIONS)
}

// A line said from a task or a call: one nobody reads any more is lost and stops nothing.
fn said(line: &str) {
  let _ = writeln!(std::io::stderr(), "bmo-face: {line}");
}

/// The account service the face declares to and asks.
#[derive(Clone)]
pub struct Account {
  address: String,
  token: String,
  chain: Chain,
  data_root: PathBuf,
  refused_said: Arc<AtomicBool>,
}

impl Account {
  pub fn new(address: &str, token: &str, data_root: PathBuf) -> Self {
    Self {
      address: address.to_owned(),
      token: token.to_owned(),
      chain: Chain::new(address, token, NAMESPACE, ASK_WAIT),
      data_root,
      refused_said: Arc::default(),
    }
  }

  /// The account service `WEB_ADDRESS` names, with the token `WEB_TOKEN` or the file `WEB_TOKEN_FILE` holds:
  /// read from the face's own settings where they name the address, else from the data root's `env/web.env`.
  /// None where neither names one, and an error where one is named with no token that reads.
  pub fn of(settings: &Settings) -> Result<Option<Self>, String> {
    let data_root = settings.data_root()?;
    let shared;
    let source = if settings.named("WEB_ADDRESS").is_some() {
      settings
    } else {
      shared = Settings::from_parts(HashMap::new(), &data_root.join(ACCOUNT_FILE))?;
      &shared
    };
    let Some(address) = source.named("WEB_ADDRESS") else {
      return Ok(None);
    };
    let token = match source.named("WEB_TOKEN") {
      Some(token) => token,
      None => {
        let file = source
          .named("WEB_TOKEN_FILE")
          .ok_or("WEB_ADDRESS is set and neither WEB_TOKEN nor WEB_TOKEN_FILE is")?;
        std::fs::read_to_string(&file)
          .map_err(|why| format!("the account service's token {file} cannot be read: {why}"))?
      }
    };
    let token = token.trim();
    if token.is_empty() {
      return Err("the account service's token is empty".to_owned());
    }
    Ok(Some(Self::new(&address, token, data_root)))
  }

  /// The unit's declaration and then its attachment at the address `listening`, made in the background as soon
  /// as the account service answers.
  pub fn declare_in_background(&self, listening: String) {
    let account = self.clone();

    tokio::spawn(async move {
      account.declare().await;
      account.attach(&listening).await;
    });
  }

  async fn declare(&self) {
    let ready = designed().and_then(|lines| Ok((identity_key(&self.data_root, NAMESPACE)?, lines)));
    let (key, lines) = match ready {
      Ok(ready) => ready,
      Err(why) => return said(&format!("no relation is declared: {why}")),
    };
    match self.chain.declare_when_answered(&key, &lines, DECLARE_PAUSE).await {
      Ok(()) => said(&format!("{} relations declared to the account service", lines.len())),
      Err(why) => said(&format!("the relations were not declared: {why}")),
    }
  }

  // The unit's attachment stated at the address `listening` under its key, as soon as the account service
  // answers; a refusal is said once and not asked again.
  async fn attach(&self, listening: &str) {
    let ready = attach::offer().and_then(|offer| Ok((identity_key(&self.data_root, NAMESPACE)?, offer)));
    let (key, offer) = match ready {
      Ok(ready) => ready,
      Err(why) => return said(&format!("the attachment is not stated: {why}")),
    };
    let web = bmo_app_attach::Account::new(&self.address, &self.token, &key);

    if let Err(why) = web.announce_when_answered(listening, &offer, DECLARE_PAUSE).await {
      said(&format!("the attachment was not stated: {why}"));
    }
  }

  // Whether the unit behind `key` holds what is needed, asked under the face's own key too, and once more on the
  // token alone where the account service refuses that key.
  async fn holds(&self, key: &str, need: Need) -> Result<bool, String> {
    let asked = match identity_key(&self.data_root, NAMESPACE) {
      Ok(own) => {
        let keyed = self.chain.clone().keyed(own);
        match keyed.check_caller(key, need.relation, need.object, None).await {
          Err(why) if refused(&why) => {
            if !self.refused_said.swap(true, Ordering::Relaxed) {
              said("the account service refused the face's key; asked again on its token alone");
            }
            self.chain.check_caller(key, need.relation, need.object, None).await
          }
          answered => answered,
        }
      }
      Err(_) => self.chain.check_caller(key, need.relation, need.object, None).await,
    };
    asked.map(|verdict| verdict.holds)
  }
}

// Whether the chain's client says the account service refused the call's credentials.
fn refused(why: &str) -> bool {
  ["401", "403"]
    .iter()
    .any(|status| why.starts_with(&format!("the account service answered {status} ")))
}

/// The face's own lines and the account service, where one is named.
#[derive(Clone)]
pub struct Admission {
  account: Option<Account>,
  designed: Arc<[Designed]>,
}

impl Admission {
  pub fn new(account: Option<Account>, designed: Vec<Designed>) -> Self {
    Self {
      account,
      designed: designed.into(),
    }
  }

  /// Whether the face's own lines give what is needed to everyone.
  pub fn opens(&self, need: Need) -> bool {
    opens_to_anyone(&self.designed, need.relation, need.object)
  }

  /// Whether the face's own lines give what is needed to every signed-in person.
  pub fn gives_signed_in(&self, need: Need) -> bool {
    self
      .designed
      .iter()
      .any(|line| line.subject == "user:*" && line.relation == need.relation && line.object == need.object)
  }

  /// Whether an account service stands to answer for a key.
  pub fn asks_keys(&self) -> bool {
    self.account.is_some()
  }

  /// Whether the unit behind `key` holds what is needed; with no account service, no key holds anything.
  pub async fn holds(&self, key: &str, need: Need) -> Result<bool, String> {
    match &self.account {
      Some(account) => account.holds(key, need).await,
      None => Ok(false),
    }
  }
}
