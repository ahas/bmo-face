//! The speech engine as the displayer calls it (docs/face.md, 「What it hears」; bmo-app-sdk's `docs/slots.md`,
//! 「receiver/speech」): whoever fills the slot, its one event stream, the live talks standing and a briefing's
//! sound, each under the face's key alone, read afresh on every call.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bmo_app_attach::{Account, Slots};
use hyper::Response;
use hyper::body::{Bytes, Incoming};
use serde_json::Value;

use crate::http::{Events, Fault, Service};

/// The slot the face hears from.
const SLOT: &str = "receiver/speech";

/// The face's own unit, which its key is kept under.
const UNIT: &str = "face";

/// Who fills the speech slot, as the account service this machine names answers it.
#[derive(Clone)]
pub struct SpeechSlot {
  slots: Arc<Slots>,
  data_root: PathBuf,
}

/// The engine filling the slot at one address.
#[derive(Clone)]
pub struct SpeechEngine {
  pub address: String,
  service: Service,
  data_root: PathBuf,
}

/// Why the engine could not be asked.
#[derive(Debug)]
pub enum Unasked {
  /// The face's key does not read.
  NoKey(String),
  /// The engine was asked and the call came to nothing.
  Fault(Fault),
}

impl std::fmt::Display for Unasked {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Unasked::NoKey(why) => write!(formatter, "the face's key: {why}"),
      Unasked::Fault(fault) => fault.fmt(formatter),
    }
  }
}

impl From<Fault> for Unasked {
  fn from(fault: Fault) -> Unasked {
    Unasked::Fault(fault)
  }
}

impl SpeechSlot {
  /// The slot read under the face's key, each read reused for `pace`; none where the machine names no account
  /// service.
  pub fn of_machine(data_root: &Path, pace: Duration) -> Result<Option<SpeechSlot>, String> {
    Ok(Account::of_machine(data_root, UNIT)?.map(|account| SpeechSlot {
      slots: Arc::new(Slots::new(account).reusing(pace)),
      data_root: data_root.to_owned(),
    }))
  }

  /// The engine filling the slot now, none where nothing does; an error is a list that was never read.
  pub async fn engine(&self) -> Result<Option<SpeechEngine>, String> {
    let filled = self.slots.first(SLOT).await.map_err(|why| format!("who fills {SLOT}: {why}"))?;

    Ok(filled.map(|one| {
      let address = one.address.trim_end_matches('/').to_owned();

      SpeechEngine {
        service: Service::new(&address),
        address,
        data_root: self.data_root.clone(),
      }
    }))
  }
}

impl SpeechEngine {
  fn key(&self) -> Result<String, Unasked> {
    bmo_chain::identity_key(&self.data_root, UNIT).map_err(Unasked::NoKey)
  }

  /// The engine's event stream, from a cursor's query.
  pub async fn events(&self, query: &str) -> Result<Events, Unasked> {
    let key = self.key()?;

    Ok(self.service.events(&format!("/events{query}"), Some(&key)).await?)
  }

  /// The talks standing and where their lines are heard.
  pub async fn live_talks(&self) -> Result<Value, Unasked> {
    let key = self.key()?;

    let bytes = self.service.bytes("/live-talks", Some(&key)).await?;

    serde_json::from_slice(&bytes)
      .map_err(|fault| Unasked::Fault(Fault::Unreachable(format!("the answer is not JSON: {fault}"))))
  }

  /// A briefing's sound as it comes, from its first byte on while it is still being made.
  pub async fn sound_coming(&self, briefing: i64) -> Result<Response<Incoming>, Unasked> {
    let key = self.key()?;

    Ok(self.service.get(&format!("/briefings/{briefing}/sound"), Some(&key), None).await?)
  }

  /// A briefing's sound, whole.
  pub async fn sound(&self, briefing: i64) -> Result<Bytes, Unasked> {
    let key = self.key()?;

    Ok(self.service.bytes(&format!("/briefings/{briefing}/sound"), Some(&key)).await?)
  }
}
