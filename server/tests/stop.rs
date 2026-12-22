//! The server's stop (docs/face.md, 「The server」): what a SIGTERM ends, what it answers first, and what
//! a restarted server takes up again.

use std::time::Duration;

use axum::body::Bytes;
use serde_json::{Value, json};

use crate::face::{Face, default_document, frame, read_to_end};

#[tokio::test]
async fn a_stop_ends_the_streams_takes_no_new_connection_and_answers_the_call_in_hand_whole() {
  let (face, held) = Face::beside_held().await;
  let mut face = face.start().await;
  let bearer = [("authorization", "Bearer tok")];

  let mut saves = face.open("GET", "/bmo-face/api/faces/events", &[], Bytes::new()).await.into_body();
  assert!(frame(&mut saves).await.starts_with("event: faces"));
  let mut listener = face
    .open("GET", "/bmo-face/bmo/api/briefing/events", &bearer, Bytes::new())
    .await
    .into_body();
  assert_eq!(frame(&mut listener).await, "event: keep\ndata: {}\n\n");

  let sound = face.call("GET", "/bmo-face/bmo/api/media/audio/1/2", &bearer, "");
  let stopping = async {
    held.asked.notified().await;
    face.terminate();
    read_to_end(&mut saves).await;
    read_to_end(&mut listener).await;
    // The sound is still held, so a refused connection is the drain's and not the server's end.
    for _ in 0..500 {
      if !face.takes_connections().await {
        break;
      }
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!face.takes_connections().await, "a stopping server still takes connections");
    held.release.notify_one();
  };
  let ((status, _, body), ()) = tokio::join!(sound, stopping);
  assert_eq!((status, body.as_str()), (200, "OggS"));

  assert!(face.ended().await.success());
  assert!(face.said().contains("bmo-face: stopping"), "{}", face.said());
}

#[tokio::test]
async fn a_call_still_in_hand_past_the_stops_deadline_ends_with_the_server() {
  let (mut face, held) = Face::beside_held().await;
  face.drain_ms = Some("100");
  let mut face = face.start().await;

  let sound = face.try_open(
    "GET",
    "/bmo-face/bmo/api/media/audio/1/2",
    &[("authorization", "Bearer tok")],
    Bytes::new(),
  );
  let stopping = async {
    held.asked.notified().await;
    face.terminate();
  };
  let (answered, ()) = tokio::join!(sound, stopping);
  assert!(answered.is_err(), "a held call was answered: {answered:?}");

  assert!(face.ended().await.success());
  assert!(face.said().contains("end with the server"), "{}", face.said());
}

#[tokio::test]
async fn a_server_whose_output_nobody_reads_any_more_still_drains_on_a_stop() {
  let mut face = Face::new(None, false).await;
  face.output_unread = true;
  let mut face = face.start().await;

  face.terminate();
  assert!(face.ended().await.success(), "{}", face.said());
  assert!(!face.said().contains("panicked"), "{}", face.said());
}

#[tokio::test]
async fn a_display_whose_stream_a_stop_ended_finds_the_restarted_server_and_the_editor_saves_on() {
  let mut face = Face::new(None, true).await.start().await;
  let cookie = face.login().await;
  let mut saves = face.open("GET", "/bmo-face/api/faces/events", &[], Bytes::new()).await.into_body();
  assert_eq!(frame(&mut saves).await, "event: faces\ndata: {\"savedAt\":0}\n\n");

  face.terminate();
  read_to_end(&mut saves).await;
  assert!(face.ended().await.success());
  let port = face.port;
  let face = face.start().await;
  assert_eq!(face.port, port, "the restarted server took another port");

  // The display opens its stream again where it was, and the editor saves with the session it signed
  // in with before the restart.
  let mut saves = face.open("GET", "/bmo-face/api/faces/events", &[], Bytes::new()).await.into_body();
  assert_eq!(frame(&mut saves).await, "event: faces\ndata: {\"savedAt\":0}\n\n");
  let (status, _, body) = face
    .write(
      "PUT",
      "/bmo-face/api/faces",
      &json!({ "document": default_document(), "basedOn": 0 }),
      &[("cookie", &cookie)],
    )
    .await;
  assert_eq!(status, 200, "{body}");
  let saved: Value = serde_json::from_str(&body).unwrap();
  let announced = format!("event: faces\ndata: {}\n\n", json!({ "savedAt": saved["savedAt"] }));
  while frame(&mut saves).await != announced {}
}
