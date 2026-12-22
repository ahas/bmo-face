//! The face server's wire contract (docs/face.md, 「The server」), asked of the binary as a display, the
//! editor and a stranger ask it (the stand is `face`).

use axum::body::Bytes;
use bmo_face::store::document_text;
use futures_util::StreamExt;
use http_body_util::StreamBody;
use hyper::body::Frame;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, Executor};
use tokio::net::TcpStream;

use crate::face::{Face, HOST, ORIGIN, default_document, frame};

#[tokio::test]
async fn the_screen_is_served_for_every_path_that_is_not_the_servers() {
  let face = Face::new(None, true).await.start().await;

  let (status, headers, body) = face.get("/bmo-face/edit").await;
  assert_eq!((status, body.as_str()), (200, "<!doctype html><title>face</title>"));
  assert!(headers["content-type"].to_str().unwrap().contains("text/html"));
  assert_eq!(headers["cache-control"], "no-cache");
  let (status, headers, _) = face.get("/bmo-face/_nuxt/app.js").await;
  assert_eq!(status, 200);
  assert!(headers["cache-control"].to_str().unwrap().contains("immutable"));
  assert_eq!(face.get("/bmo-face/_nuxt/builds/latest.json").await.2, r#"{"id":"build-1"}"#);
  // A path is read as a browser reads it: dots climbing out of the prefix leave it, and a file above
  // the screen is never served.
  assert_eq!(face.get("/bmo-face/%2e%2e/secret.txt").await.0, 404);
  assert_eq!(face.get("/bmo-face/edit/%2e%2e/_nuxt/app.js").await.2, "export {}");
  assert_eq!(face.get("/bmo-face/_nuxt/%2e%2e/%2e%2e/%2e%2e/secret.txt").await.0, 404);

  let (status, headers, _) = face.get("/bmo-face?x=1").await;
  assert_eq!((status, headers["location"].to_str().unwrap()), (308, "/bmo-face/?x=1"));
  assert_eq!(face.get("/elsewhere").await.0, 404);
  let (status, _, body) = face.call("HEAD", "/bmo-face/", &[], "").await;
  assert_eq!((status, body.as_str()), (200, ""));
}

#[tokio::test]
async fn the_document_is_read_openly_and_a_new_data_root_starts_from_the_default() {
  let face = Face::new(None, true).await.start().await;

  let (status, headers, body) = face.get("/bmo-face/api/faces").await;
  assert_eq!(status, 200);
  assert_eq!(headers["cache-control"], "no-store");
  assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), default_document());
  assert_eq!(std::fs::read_to_string(face.faces_file()).unwrap(), document_text(&default_document()));
}

#[tokio::test]
async fn a_read_never_writes_the_document() {
  let face = Face::new(None, true).await.start().await;
  let mut underneath = default_document();
  underneath["colors"]["body"] = json!("#010203");
  let text = underneath.to_string();
  std::fs::write(face.faces_file(), &text).unwrap();

  assert_eq!(face.document().await["colors"]["body"], "#010203");
  assert_eq!(std::fs::read_to_string(face.faces_file()).unwrap(), text);
}

#[tokio::test]
async fn a_save_needs_a_session_this_site_and_the_version_it_was_edited_from() {
  let face = Face::new(None, true).await.start().await;
  let mut edited = default_document();
  edited["colors"]["body"] = json!("#112233");
  let save = json!({ "document": edited, "basedOn": 0 });

  assert_eq!(face.write("PUT", "/bmo-face/api/faces", &save, &[]).await.0, 401);
  let cookie = face.login().await;
  assert_eq!(
    face
      .write(
        "PUT",
        "/bmo-face/api/faces",
        &save,
        &[("cookie", &cookie), ("origin", "http://evil.test")]
      )
      .await
      .0,
    403
  );

  let (status, _, body) = face.write("PUT", "/bmo-face/api/faces", &save, &[("cookie", &cookie)]).await;
  assert_eq!(status, 200);
  let saved: Value = serde_json::from_str(&body).unwrap();
  assert!(saved["savedAt"].as_u64().unwrap() > 0);
  assert_eq!(saved["colors"]["body"], "#112233");
  assert_eq!(face.document().await, saved);

  let (status, _, body) = face.write("PUT", "/bmo-face/api/faces", &save, &[("cookie", &cookie)]).await;
  let stale: Value = serde_json::from_str(&body).unwrap();
  assert_eq!(status, 409);
  assert!(stale["error"].as_str().unwrap().contains("다른 창"));
  assert_eq!(stale["current"]["savedAt"], saved["savedAt"]);

  // A document the check refuses is refused, and nothing is written.
  let mut broken = saved.clone();
  broken["talk"] = json!([]);
  let (status, _, body) = face
    .write(
      "PUT",
      "/bmo-face/api/faces",
      &json!({ "document": broken, "basedOn": saved["savedAt"] }),
      &[("cookie", &cookie)],
    )
    .await;
  let refused: Value = serde_json::from_str(&body).unwrap();
  assert_eq!(
    (status, &refused["refusal"]),
    (400, &json!({ "code": "anchors", "at": [], "least": 1, "most": 32 }))
  );
  assert_eq!(refused["error"], "The document is refused: anchors");
  assert_eq!(face.document().await, saved);

  // A body that does not read, or names no document or no version it was edited from, is a 400 naming it.
  let headers = [("origin", ORIGIN), ("cookie", cookie.as_str())];
  let (status, _, body) = face.call("PUT", "/bmo-face/api/faces", &headers, "not json").await;
  assert_eq!(status, 400);
  assert!(body.contains("not JSON"), "{body}");
  let (status, _, body) = face
    .write(
      "PUT",
      "/bmo-face/api/faces",
      &json!({ "basedOn": saved["savedAt"] }),
      &[("cookie", &cookie)],
    )
    .await;
  assert_eq!(status, 400);
  assert!(body.contains("`document`"), "{body}");
  let (status, _, body) = face
    .write("PUT", "/bmo-face/api/faces", &json!({ "document": saved }), &[("cookie", &cookie)])
    .await;
  assert_eq!(status, 400);
  assert!(body.contains("`basedOn`"), "{body}");
  assert_eq!(face.document().await, saved);

  // Nothing larger than the server takes is read: a body declared past the limit is answered before
  // the rest of it is sent, which here never comes.
  let stream = TcpStream::connect(("127.0.0.1", face.port)).await.unwrap();
  let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
  tokio::spawn(connection);
  let first = futures_util::stream::iter([Ok::<_, std::convert::Infallible>(Frame::data(
    Bytes::from_static(b"{\"document\":\""),
  ))]);
  let body = StreamBody::new(first.chain(futures_util::stream::pending()));
  let request = hyper::Request::put("/bmo-face/api/faces")
    .header("host", HOST)
    .header("origin", ORIGIN)
    .header("cookie", &cookie)
    .header("content-length", "2500000")
    .body(body)
    .unwrap();
  let answer = sender.send_request(request).await.unwrap();
  assert_eq!(answer.status(), 413);
}

#[tokio::test]
async fn every_open_display_hears_each_save_and_a_keep_frame_between() {
  let face = Face::new(None, true).await.start().await;
  let answer = face.open("GET", "/bmo-face/api/faces/events", &[], Bytes::new()).await;
  assert_eq!(answer.headers()["content-type"], "text/event-stream");
  let mut stream = answer.into_body();
  assert_eq!(frame(&mut stream).await, "event: faces\ndata: {\"savedAt\":0}\n\n");

  let cookie = face.login().await;
  let (_, _, body) = face
    .write(
      "PUT",
      "/bmo-face/api/faces",
      &json!({ "document": default_document(), "basedOn": 0 }),
      &[("cookie", &cookie)],
    )
    .await;
  let saved: Value = serde_json::from_str(&body).unwrap();
  let mut heard = Vec::new();
  while !heard.iter().any(|one: &String| one.starts_with("event: faces"))
    || !heard.iter().any(|one| one.starts_with("event: keep"))
  {
    heard.push(frame(&mut stream).await);
  }
  assert!(
    heard.contains(&format!("event: faces\ndata: {}\n\n", json!({ "savedAt": saved["savedAt"] }))),
    "{heard:?}"
  );
  assert!(heard.contains(&"event: keep\ndata: {}\n\n".to_owned()));
}

#[tokio::test]
async fn the_editor_logs_in_against_bmos_accounts_with_a_session_of_this_servers_own() {
  let face = Face::new(None, true).await.start().await;

  assert_eq!(
    face
      .write("POST", "/bmo-face/api/login", &json!({ "name": "owner", "password": "wrong" }), &[])
      .await
      .0,
    401
  );
  assert_eq!(face.write("POST", "/bmo-face/api/login", &json!({ "name": 7 }), &[]).await.0, 400);
  assert_eq!(face.get("/bmo-face/api/me").await.0, 401);

  let (_, headers, _) = face
    .write(
      "POST",
      "/bmo-face/api/login",
      &json!({ "name": "owner", "password": "secret" }),
      &[("x-forwarded-proto", "https")],
    )
    .await;
  let set = headers["set-cookie"].to_str().unwrap();
  assert!(set.starts_with("bmo_face="));
  assert!(
    set.ends_with("; Path=/bmo-face; HttpOnly; SameSite=Strict; Max-Age=604800; Secure"),
    "{set}"
  );

  let cookie = face.login().await;
  let (status, _, body) = face.call("GET", "/bmo-face/api/me", &[("cookie", &cookie)], "").await;
  assert_eq!(
    (status, serde_json::from_str::<Value>(&body).unwrap()),
    (200, json!({ "name": "owner" }))
  );
  let (status, headers, _) =
    face.write("POST", "/bmo-face/api/logout", &json!({}), &[("cookie", &cookie)]).await;
  assert_eq!(status, 204);
  assert_eq!(headers["set-cookie"], "bmo_face=; Path=/bmo-face; HttpOnly; SameSite=Strict; Max-Age=0");
  assert_eq!(face.call("GET", "/bmo-face/api/me", &[("cookie", &cookie)], "").await.0, 401);
  assert_eq!(
    face
      .call("GET", "/bmo-face/api/nothing", &[("cookie", &face.login().await)], "")
      .await
      .0,
    404
  );
}

#[tokio::test]
async fn a_session_made_before_the_prefix_still_opens_the_editor() {
  let face = Face::new(None, true).await;
  // A bare token as sessions were minted before `sk-bmo-`, stored by its hash as the server stores one.
  let bare = "ab".repeat(32);
  let options = SqliteConnectOptions::new()
    .filename(face.root().join("data/face.db"))
    .create_if_missing(true);
  let mut sessions = SqliteConnection::connect_with(&options).await.unwrap();
  sessions
    .execute("CREATE TABLE sessions (token TEXT PRIMARY KEY, name TEXT NOT NULL, expires INTEGER NOT NULL)")
    .await
    .unwrap();
  sqlx::query("INSERT INTO sessions VALUES (?, 'owner', ?)")
    .bind(format!("{:x}", Sha256::digest(bare.as_bytes())))
    .bind(i64::MAX)
    .execute(&mut sessions)
    .await
    .unwrap();
  sessions.close().await.unwrap();
  let face = face.start().await;

  let cookie = format!("bmo_face={bare}");
  let (status, _, body) = face.call("GET", "/bmo-face/api/me", &[("cookie", &cookie)], "").await;
  assert_eq!(
    (status, serde_json::from_str::<Value>(&body).unwrap()),
    (200, json!({ "name": "owner" }))
  );
}

#[tokio::test]
async fn an_address_that_keeps_failing_to_log_in_is_held_off() {
  let face = Face::new(None, true).await.start().await;
  let mut last = 0;
  for _ in 0..21 {
    last = face
      .write("POST", "/bmo-face/api/login", &json!({ "name": "owner", "password": "wrong" }), &[])
      .await
      .0;
  }
  assert_eq!(last, 429);
}

#[tokio::test]
async fn the_listener_routes_pass_to_bmo_with_the_bearer_and_no_cookie_either_way() {
  let face = Face::new(None, true).await.start().await;

  let (status, headers, body) = face
    .call(
      "GET",
      "/bmo-face/bmo/api/briefing/events?after=7&run=r1",
      &[("authorization", "Bearer tok"), ("cookie", "bmo_face=x")],
      "",
    )
    .await;
  assert_eq!((status, body.as_str()), (200, "event: keep\ndata: {}\n\n"));
  assert_eq!(headers["content-type"], "text/event-stream");
  assert!(headers.get("set-cookie").is_none());
  let asked = face.asked();
  assert_eq!(
    (asked[0].method.as_str(), asked[0].target.as_str()),
    ("GET", "/bmo/api/briefing/events?after=7&run=r1")
  );
  assert_eq!(asked[0].headers["authorization"], "Bearer tok");
  assert!(asked[0].headers.get("cookie").is_none());

  let (status, headers, _) = face
    .call(
      "GET",
      "/bmo-face/bmo/api/media/audio/-100123/8784",
      &[("authorization", "Bearer tok"), ("range", "bytes=0-")],
      "",
    )
    .await;
  assert_eq!((status, headers["content-range"].to_str().unwrap()), (206, "bytes 0-3/4"));
  face
    .write(
      "POST",
      "/bmo-face/bmo/api/app/login",
      &json!({ "name": "owner", "password": "secret", "device": "케이스" }),
      &[],
    )
    .await;
  face
    .write(
      "POST",
      "/bmo-face/bmo/api/briefing/stop",
      &json!({ "chatId": 1, "messageId": 2 }),
      &[("authorization", "Bearer tok")],
    )
    .await;
  let asked: Vec<String> =
    face.asked().iter().map(|one| format!("{} {}", one.method, one.target)).collect();
  assert_eq!(
    asked[1..],
    [
      "GET /bmo/api/media/audio/-100123/8784",
      "POST /bmo/api/app/login",
      "POST /bmo/api/briefing/stop"
    ]
  );
  assert_eq!(face.asked()[1].headers["range"], "bytes=0-");

  // Every other route of BMO's is refused without asking it.
  let before = face.asked().len();
  assert_eq!(face.get("/bmo-face/bmo/api/todo").await.0, 404);
  assert_eq!(face.get("/bmo-face/bmo/api/briefing/stop").await.0, 404);
  assert_eq!(face.write("POST", "/bmo-face/bmo/api/briefing/events", &json!({}), &[]).await.0, 404);
  assert_eq!(face.asked().len(), before);

  // A refusal keeps BMO's status and none of its body, which names addresses inside the machine.
  let (status, _, body) = face
    .call("GET", "/bmo-face/bmo/api/briefing/events", &[("authorization", "Bearer gone")], "")
    .await;
  assert_eq!(status, 401);
  assert!(!body.contains("127.0.0.1"), "{body}");
}

#[tokio::test]
async fn a_bmo_that_does_not_answer_is_a_502() {
  let face = Face::new(None, false).await.start().await;
  assert_eq!(face.get("/bmo-face/bmo/api/briefing/events").await.0, 502);
}

#[tokio::test]
async fn a_stored_document_that_is_not_json_stops_the_start() {
  // The store's own test keeps that the file is left as it stands.
  let face = Face::new(Some("{ half a docu"), true).await;
  let stored = face.root().join("data/faces.json");
  let said = face.refused().await;
  assert!(said.contains(&format!("{} is not JSON", stored.display())), "{said}");
}

#[tokio::test]
async fn a_server_without_the_consoles_address_does_not_start() {
  let mut face = Face::new(None, true).await;
  face.console_url = String::new();
  let said = face.refused().await;
  assert!(said.contains("BMO_CONSOLE_URL is not set"), "{said}");
}
