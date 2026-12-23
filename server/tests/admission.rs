//! The face's own relations: what its `relations.toml` declares, and the routes that open only while a line of it
//! gives them, each asked of the server built in this process from lines with one left out.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bmo_chain::Designed;
use bmo_face::accounts::Accounts;
use bmo_face::admission::{Admission, DOCUMENT, Need, SCREEN, SIGN_IN, designed};
use bmo_face::console::Console;
use bmo_face::handler::{Face, router};
use bmo_face::login::EditorLogin;
use bmo_face::store::{FaceStore, default_document};
use http_body_util::Full;
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, Executor};
use tokio::net::TcpListener;

const SESSION: &str = "a-session";

#[test]
fn every_line_stands_inside_the_faces_namespace_with_a_subject_the_account_service_takes() {
  let lines = designed().expect("the relations read");
  assert!(!lines.is_empty());
  let mut seen = Vec::new();
  for line in &lines {
    let asked = line.subject == "service:face";
    assert!(asked || line.object.starts_with("face/"), "{} is outside the namespace", line.object);
    assert!(!line.why.trim().is_empty() && line.why.is_ascii(), "{} has no English why", line.object);
    assert!(
      ["owner", "editor", "viewer", "member", "admin", "act_for"].contains(&line.relation.as_str()),
      "{} is no relation",
      line.relation
    );
    let subject = line.subject.as_str();
    assert!(
      subject.starts_with("service:") || ["public:anyone", "user:*", "system:root"].contains(&subject),
      "{subject} is no subject a unit may declare"
    );
    // The account service refuses the whole declaration where a line gives anyone more than a read.
    assert!(
      subject != "public:anyone" || line.relation == "viewer",
      "{} is open to more than a read",
      line.object
    );
    let triple = (subject, line.relation.as_str(), line.object.as_str());
    assert!(!seen.contains(&triple), "{triple:?} stands twice");
    seen.push(triple);
  }
}

/// The server of a face whose lines are `lines`, with a screen, a default document and one editor's session.
struct Served {
  base: String,
  _root: tempfile::TempDir,
}

async fn served(lines: Vec<Designed>) -> Served {
  let root = tempfile::tempdir().unwrap();
  std::fs::create_dir_all(root.path().join("public")).unwrap();
  std::fs::write(root.path().join("public/index.html"), "<!doctype html>").unwrap();
  let store = FaceStore::new(root.path().to_owned(), || 1_000);
  store.prepare().unwrap();
  let accounts = Accounts::at(&root.path().join("archive.db").to_string_lossy()).unwrap();
  let login = EditorLogin::open(root.path(), accounts, || 1_000).await.unwrap();
  let options = SqliteConnectOptions::new().filename(root.path().join("face.db"));
  let mut sessions = SqliteConnection::connect_with(&options).await.unwrap();
  sessions
    .execute(
      sqlx::query("INSERT INTO sessions VALUES (?, 'owner', ?)")
        .bind(format!("{:x}", Sha256::digest(SESSION.as_bytes())))
        .bind(i64::MAX),
    )
    .await
    .unwrap();
  sessions.close().await.unwrap();
  let admission = Admission::new(None, lines);
  let console = Console::new(&root.path().join("console"), None, admission.clone()).unwrap();
  let face = Face::new(
    store,
    login,
    root.path().join("public"),
    "http://127.0.0.1:9/bmo".to_owned(),
    Duration::from_secs(5),
    console,
    admission,
  );
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let app = router(Arc::new(face)).into_make_service_with_connect_info::<SocketAddr>();
  tokio::spawn(async move { axum::serve(listener, app).await });
  Served { base, _root: root }
}

impl Served {
  async fn status(&self, method: &str, path: &str, body: String) -> u16 {
    let request = hyper::Request::builder()
      .method(method)
      .uri(format!("{}{path}", self.base))
      .header("origin", &self.base)
      .header("cookie", format!("bmo_face={SESSION}"))
      .body(Full::new(Bytes::from(body)))
      .unwrap();
    let client = Client::builder(TokioExecutor::new()).build_http();
    client.request(request).await.unwrap().status().as_u16()
  }

  // What each open route answers: the screen, the document, its saves, a sign-in with a wrong password, and a
  // signed-in save.
  async fn open_routes(&self) -> [u16; 5] {
    let login = json!({ "name": "owner", "password": "wrong" }).to_string();
    let save = json!({ "document": default_document(), "basedOn": 0 }).to_string();
    [
      self.status("GET", "/bmo-face/", String::new()).await,
      self.status("GET", "/bmo-face/api/faces", String::new()).await,
      self.status("GET", "/bmo-face/api/faces/events", String::new()).await,
      self.status("POST", "/bmo-face/api/login", login).await,
      self.status("PUT", "/bmo-face/api/faces", save).await,
    ]
  }
}

#[tokio::test]
async fn each_open_route_is_refused_once_the_line_that_gives_it_is_left_out() {
  let without = |need: Need| {
    let mut lines = designed().unwrap();
    lines.retain(|line| line.object != need.object);
    lines
  };

  assert_eq!(served(designed().unwrap()).await.open_routes().await, [200, 200, 200, 401, 200]);
  assert_eq!(served(without(SCREEN)).await.open_routes().await, [403, 403, 403, 401, 200]);
  assert_eq!(served(without(SIGN_IN)).await.open_routes().await, [200, 200, 200, 403, 200]);
  assert_eq!(served(without(DOCUMENT)).await.open_routes().await, [200, 200, 200, 401, 403]);
}
