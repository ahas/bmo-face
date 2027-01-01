//! A talk's line's sound heard as it comes (docs/face.md, 「Following a talk」): fetched from its first byte
//! while it is being made, decoded on a thread that may wait, its frames told as they stand, and asked again
//! from the start where it is cut off or not there yet, until the caller lets the fetch go.

use std::io;
use std::time::Duration;

use bmo_face_core::hearing::Heard;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::header::CONTENT_TYPE;
use tokio::sync::mpsc;
use tokio::time::sleep;

use crate::engine::SpeechEngine;
use crate::journal::say;
use crate::listener::Backoff;
use crate::sound::{Coming, hear_coming};

/// The longest wait before a line's sound is asked again, since the line goes on meanwhile.
const LAST_ASK: Duration = Duration::from_secs(1);
/// The most runs of frames told as one.
const BATCH: usize = 64;

/// Hears line `line`'s sound to its end, telling each further run of frames with the number of its first.
pub async fn hear_line(
  engine: SpeechEngine,
  line: i64,
  first_retry: Duration,
  tell: impl Fn(usize, Vec<Heard>),
) {
  let mut backoff = Backoff::new(first_retry);
  let mut told = None;
  while let Err(fault) = hear_once(&engine, line, &tell).await {
    // The same fault said once while it lasts.
    if told.as_ref() != Some(&fault) {
      say(&format!("line {line}'s sound: {fault}"));
      told = Some(fault);
    }
    sleep(backoff.next_wait().min(LAST_ASK)).await;
  }
}

async fn hear_once(
  engine: &SpeechEngine,
  line: i64,
  tell: &impl Fn(usize, Vec<Heard>),
) -> Result<(), String> {
  let answer = engine.sound_coming(line).await.map_err(|fault| fault.to_string())?;
  let kind = answer.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok());
  let kind = kind.unwrap_or_default().to_owned();
  let (pieces, coming) = mpsc::unbounded_channel();
  let (frames, mut heard) = mpsc::unbounded_channel::<Vec<Heard>>();
  let decoding = tokio::task::spawn_blocking(move || {
    hear_coming(&kind, Coming::new(coming), |more| {
      let _ = frames.send(more);
    })
  });
  let telling = async {
    let mut from = 0;
    let mut batch = Vec::new();
    while heard.recv_many(&mut batch, BATCH).await > 0 {
      let run: Vec<Heard> = batch.drain(..).flatten().collect();
      let count = run.len();
      tell(from, run);
      from += count;
    }
  };
  tokio::join!(carry(answer.into_body(), pieces), telling);
  decoding.await.map_err(|fault| fault.to_string())?
}

/// Hands the body's pieces to the decoder, a break in it as an error.
async fn carry(mut body: Incoming, pieces: mpsc::UnboundedSender<io::Result<hyper::body::Bytes>>) {
  while let Some(frame) = body.frame().await {
    let piece = match frame {
      Ok(frame) => match frame.into_data() {
        Ok(data) => Ok(data),
        Err(_) => continue,
      },
      Err(fault) => Err(io::Error::other(fault)),
    };
    let broke = piece.is_err();
    if pieces.send(piece).is_err() || broke {
      return;
    }
  }
}
