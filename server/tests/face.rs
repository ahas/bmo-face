//! The stand the server's wire tests run on: the server started as a process on a free port over a scratch
//! data root, a scratch screen, a scratch console bundle, a scratch archive holding one BMO account, and a
//! stand-in for BMO's console that writes down what it was asked.

use std::io::BufRead;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use argon2::password_hash::{PasswordHasher, SaltString};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, Executor};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub(crate) const HOST: &str = "face.test";
pub(crate) const ORIGIN: &str = "http://face.test";
pub(crate) const FIXED: &str = include_str!("../../console-manifest.json");
/// The credential the scratch console calls with, as the server is given it.
pub(crate) const TOKEN: &str = "console-token";
pub(crate) const BEARER: &str = "Bearer console-token";

/// One request BMO's stand-in console was sent.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
  pub(crate) method: String,
  pub(crate) target: String,
  pub(crate) headers: HeaderMap,
}

pub(crate) type Log = Arc<Mutex<Vec<Asked>>>;

// BMO's console, standing in: a refusal with a body naming an address inside the machine for a bearer
// that is gone, and otherwise an answer carrying a cookie the server must not pass on.
pub(crate) async fn console(State(log): State<Log>, request: Request) -> Response {
  let (parts, _) = request.into_parts();
  log.lock().unwrap().push(Asked {
    method: parts.method.to_string(),
    target: parts.uri.to_string(),
    headers: parts.headers.clone(),
  });
  if parts.headers.get("authorization").is_some_and(|value| value == "Bearer gone") {
    let said = json!({ "url": "http://127.0.0.1:3210/bmo/api/briefing/events", "statusCode": 401 });
    return (StatusCode::UNAUTHORIZED, said.to_string()).into_response();
  }
  if parts.uri.path().contains("/media/audio/") {
    return (
      StatusCode::PARTIAL_CONTENT,
      [
        ("content-type", "audio/ogg"),
        ("content-range", "bytes 0-3/4"),
        ("accept-ranges", "bytes"),
      ],
      "OggS",
    )
      .into_response();
  }
  (
    StatusCode::OK,
    [("content-type", "text/event-stream"), ("set-cookie", "bmo=1")],
    "event: keep\ndata: {}\n\n",
  )
    .into_response()
}

/// When BMO's stand-in for a drain has been asked for a sound, and when it may answer.
#[derive(Clone, Default)]
pub(crate) struct Held {
  pub(crate) asked: Arc<Notify>,
  pub(crate) release: Arc<Notify>,
}

// BMO's console, standing in for a drain: a listener stream with no end, and a sound answered only once
// the test releases it.
pub(crate) async fn held_console(State(held): State<Held>, request: Request) -> Response {
  if request.uri().path().contains("/media/audio/") {
    held.asked.notify_one();
    held.release.notified().await;
    return (StatusCode::OK, [("content-type", "audio/ogg")], "OggS").into_response();
  }
  let endless =
    futures_util::stream::once(async { Ok::<_, std::convert::Infallible>("event: keep\ndata: {}\n\n") })
      .chain(futures_util::stream::pending());
  (
    StatusCode::OK,
    [("content-type", "text/event-stream")],
    axum::body::Body::from_stream(endless),
  )
    .into_response()
}

// `app` answering on a free port, as BMO's console with its base path.
pub(crate) async fn served(app: Router) -> String {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let at = listener.local_addr().unwrap();
  tokio::spawn(async move { axum::serve(listener, app).await });
  format!("http://{at}/bmo")
}

pub(crate) struct Face {
  pub(crate) dir: tempfile::TempDir,
  pub(crate) server: Option<Child>,
  pub(crate) port: u16,
  pub(crate) console: Log,
  pub(crate) console_url: String,
  /// The console's credential the server is started with; none for a server given no token.
  pub(crate) token: Option<String>,
  /// The stop's deadline in milliseconds the server is started with; none for its own.
  pub(crate) drain_ms: Option<&'static str>,
  /// Whether the server's output is a pipe read up to the port it names and then closed, as a caller
  /// that stops reading leaves it; else its output goes to its log.
  pub(crate) output_unread: bool,
  // The port of a console that is not there, held by a socket bound and never listening, so a
  // connection to it is refused and no other process takes it.
  pub(crate) _absent: Option<tokio::net::TcpSocket>,
}

impl Face {
  /// A scratch world, the stored document given in place, and BMO's console standing in or absent.
  pub(crate) async fn new(stored: Option<&str>, console_stands: bool) -> Face {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::create_dir_all(root.join("public/_nuxt/builds")).unwrap();
    std::fs::write(root.join("public/index.html"), "<!doctype html><title>face</title>").unwrap();
    std::fs::write(root.join("public/_nuxt/app.js"), "export {}").unwrap();
    std::fs::write(root.join("public/_nuxt/builds/latest.json"), r#"{"id":"build-1"}"#).unwrap();
    std::fs::write(root.join("secret.txt"), "outside the screen").unwrap();
    if let Some(stored) = stored {
      std::fs::write(root.join("data/faces.json"), stored).unwrap();
    }
    std::fs::create_dir_all(root.join("console")).unwrap();
    std::fs::write(root.join("console/bundle.js"), "export default { routes: [] };\n").unwrap();
    std::fs::write(root.join("console/bundle.css"), ".face-test { color: red }\n").unwrap();
    std::fs::write(root.join("console/words.json"), r#"{"ko":{"face":{"title":"face"}}}"#).unwrap();
    std::fs::write(root.join("console/layer.json"), json!({ "layer": vendored_layer() }).to_string())
      .unwrap();

    let hash = argon2::Argon2::default()
      .hash_password(b"secret", &SaltString::from_b64("c2NyYXRjaHNhbHQxMjM0").unwrap())
      .unwrap()
      .to_string();
    let options = SqliteConnectOptions::new().filename(root.join("archive.db")).create_if_missing(true);
    let mut archive = SqliteConnection::connect_with(&options).await.unwrap();
    archive
      .execute("CREATE TABLE web_users (name TEXT PRIMARY KEY, password_hash TEXT NOT NULL)")
      .await
      .unwrap();
    sqlx::query("INSERT INTO web_users VALUES ('owner', ?)")
      .bind(hash)
      .execute(&mut archive)
      .await
      .unwrap();
    archive.close().await.unwrap();

    let log: Log = Arc::default();
    let (console_url, absent) = if console_stands {
      (served(Router::new().fallback(console).with_state(Arc::clone(&log))).await, None)
    } else {
      let held = tokio::net::TcpSocket::new_v4().unwrap();
      held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
      (format!("http://{}/bmo", held.local_addr().unwrap()), Some(held))
    };
    Face {
      dir,
      server: None,
      port: 0,
      console: log,
      console_url,
      token: Some(TOKEN.to_owned()),
      drain_ms: None,
      output_unread: false,
      _absent: absent,
    }
  }

  /// A scratch world beside the stand-in for a drain, which the returned `Held` steers.
  pub(crate) async fn beside_held() -> (Face, Held) {
    let held = Held::default();
    let mut face = Face::new(None, false).await;
    face.console_url = served(Router::new().fallback(held_console).with_state(held.clone())).await;
    face._absent = None;
    (face, held)
  }

  pub(crate) fn root(&self) -> &Path {
    self.dir.path()
  }

  pub(crate) fn faces_file(&self) -> PathBuf {
    self.root().join("data/faces.json")
  }

  /// The account service at `address` named where the install writes it, and the face's key in its place.
  pub(crate) fn names_account(&self, address: &str) {
    std::fs::create_dir_all(self.root().join("env/identity")).unwrap();
    std::fs::write(self.root().join("env/identity/face.token"), "key-face\n").unwrap();
    std::fs::write(
      self.root().join("env/web.env"),
      format!("WEB_ADDRESS={address}\nWEB_TOKEN=account-token\n"),
    )
    .unwrap();
  }

  /// A console route asked under `bearer`, as a console relaying an administrator asks it.
  pub(crate) async fn asked_under(&self, method: &str, path: &str, bearer: &str, body: &Value) -> u16 {
    let bearer = format!("Bearer {bearer}");
    let headers = [("authorization", bearer.as_str()), ("owner-role", "administrator")];
    self.call(method, path, &headers, &body.to_string()).await.0
  }

  pub(crate) async fn start(mut self) -> Face {
    self.spawn();
    if let Some(output) = self.server.as_mut().and_then(|server| server.stdout.take()) {
      // Read until it names its port, or until its output ends with it, then closed.
      let heard = tokio::task::spawn_blocking(move || {
        std::io::BufReader::new(output)
          .lines()
          .map_while(Result::ok)
          .find_map(|line| port_named(&line))
      })
      .await
      .unwrap();
      self.port =
        heard.unwrap_or_else(|| panic!("the server never named its port; it said {}", self.said()));
      return self;
    }
    // Ready when it names its port, and never ready once it has ended without naming one.
    self.port = loop {
      if let Some(port) = self.said().lines().find_map(port_named) {
        break port;
      }
      let ended = self.server.as_mut().and_then(|server| server.try_wait().ok().flatten());
      assert!(
        ended.is_none(),
        "the server ended ({ended:?}) before it listened; it said {}",
        self.said()
      );
      tokio::time::sleep(Duration::from_millis(20)).await;
    };
    self
  }

  /// Started where it must refuse to start: what it said once it ended, failing.
  pub(crate) async fn refused(mut self) -> String {
    self.spawn();
    let status = loop {
      if let Some(status) = self.server.as_mut().and_then(|server| server.try_wait().ok().flatten()) {
        break status;
      }
      assert!(
        !self.said().contains("BMO face: http://"),
        "the server started; it said {}",
        self.said()
      );
      tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(!status.success(), "the server ended {status}; it said {}", self.said());
    self.said()
  }

  pub(crate) fn spawn(&mut self) {
    let log = std::fs::File::create(self.root().join("server.log")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_bmo-face"));
    match &self.token {
      Some(token) => command.env("BMO_FACE_TOKEN", token),
      None => command.env_remove("BMO_FACE_TOKEN"),
    };
    match self.drain_ms {
      Some(ms) => command.env("BMO_FACE_DRAIN_MS", ms),
      None => command.env_remove("BMO_FACE_DRAIN_MS"),
    };
    self.server = Some(
      command
        .env("BMO_FACE_DATA", self.root().join("data"))
        // A data root holding no env/face.env, so no install-written setting of this machine reaches it.
        .env("BMO_DATA_DIR", self.root())
        .env_remove("WEB_ADDRESS")
        .env_remove("WEB_TOKEN")
        .env_remove("WEB_TOKEN_FILE")
        // A port of its own choosing, which it names as it starts answering, so no other process
        // can take the port between its choosing and its binding; started again, the port it had.
        .env("BMO_FACE_PORT", self.port.to_string())
        .env("BMO_FACE_STATIC", self.root().join("public"))
        .env("BMO_FACE_CONSOLE", self.root().join("console"))
        .env("BMO_DB_PATH", self.root().join("archive.db"))
        .env("BMO_CONSOLE_URL", &self.console_url)
        .env("BMO_FACE_KEEP_MS", "200")
        .env_remove("BMO_ARCHIVE_URL")
        .stdin(Stdio::null())
        .stdout(if self.output_unread { Stdio::piped() } else { Stdio::from(log.try_clone().unwrap()) })
        .stderr(log)
        .process_group(0)
        .spawn()
        .expect("the server starts"),
    );
  }

  pub(crate) fn said(&self) -> String {
    std::fs::read_to_string(self.root().join("server.log")).unwrap_or_default()
  }

  /// SIGTERM to the server's process group, as the unit's stop sends it.
  pub(crate) fn terminate(&self) {
    let server = self.server.as_ref().expect("a started server");
    unsafe {
      libc::kill(-(server.id() as i32), libc::SIGTERM);
    }
  }

  /// The server's end, waited on for as long as a drain at its own deadline can take.
  pub(crate) async fn ended(&mut self) -> std::process::ExitStatus {
    let server = self.server.as_mut().expect("a started server");
    for _ in 0..1_000 {
      if let Some(status) = server.try_wait().unwrap() {
        return status;
      }
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the server had not ended 20 seconds after its stop; it said {}", self.said());
  }

  /// Whether a new connection to the server is still taken.
  pub(crate) async fn takes_connections(&self) -> bool {
    TcpStream::connect(("127.0.0.1", self.port)).await.is_ok()
  }

  pub(crate) fn asked(&self) -> Vec<Asked> {
    self.console.lock().unwrap().clone()
  }

  pub(crate) async fn open(
    &self,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
  ) -> hyper::Response<Incoming> {
    self.try_open(method, path, headers, body).await.unwrap()
  }

  /// A request sent on a connection of its own, and its answer or the failure that ended it.
  pub(crate) async fn try_open(
    &self,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
  ) -> hyper::Result<hyper::Response<Incoming>> {
    let stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
    let (mut sender, connection) =
      hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
    tokio::spawn(connection);
    let mut request = hyper::Request::builder().method(method).uri(path).header("host", HOST);
    for (name, value) in headers {
      request = request.header(*name, *value);
    }
    sender.send_request(request.body(Full::new(body)).unwrap()).await
  }

  pub(crate) async fn call(
    &self,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
  ) -> (u16, HeaderMap, String) {
    let answer = self.open(method, path, headers, Bytes::from(body.to_owned())).await;
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
  }

  pub(crate) async fn get(&self, path: &str) -> (u16, HeaderMap, String) {
    self.call("GET", path, &[], "").await
  }

  /// A write from this site, with the headers given.
  pub(crate) async fn write(
    &self,
    method: &str,
    path: &str,
    body: &Value,
    headers: &[(&str, &str)],
  ) -> (u16, HeaderMap, String) {
    let mut all: Vec<(&str, &str)> = [("origin", ORIGIN), ("content-type", "application/json")]
      .into_iter()
      .filter(|(name, _)| headers.iter().all(|(given, _)| given != name))
      .collect();
    all.extend_from_slice(headers);
    self.call(method, path, &all, &body.to_string()).await
  }

  /// The editor signed in: the session cookie as the browser sends it back.
  pub(crate) async fn login(&self) -> String {
    let (status, headers, _) = self
      .write("POST", "/bmo-face/api/login", &json!({ "name": "owner", "password": "secret" }), &[])
      .await;
    assert_eq!(status, 200);
    headers["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned()
  }

  pub(crate) async fn document(&self) -> Value {
    serde_json::from_str(&self.get("/bmo-face/api/faces").await.2).unwrap()
  }

  /// The manifest as a console reads it.
  pub(crate) async fn manifest(&self) -> (u16, Value) {
    let (status, _, body) =
      self.call("GET", "/bmo-face/console-manifest", &[("authorization", BEARER)], "").await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
  }
}

/// The screen's project, where the vendored bmo-ui stands.
pub(crate) fn client() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../client")
}

/// The bmo-ui release file the screen vendors, as its package manifest names it.
pub(crate) fn vendored_release() -> PathBuf {
  let manifest: Value =
    serde_json::from_str(&std::fs::read_to_string(client().join("package.json")).unwrap()).unwrap();
  let entry = manifest["devDependencies"]["bmo-ui"].as_str().expect("the screen vendors bmo-ui");
  client().join(entry.strip_prefix("file:").expect("bmo-ui is vendored as a file"))
}

/// The layer the vendored release's bundle build names, as the installed release states it.
pub(crate) fn vendored_layer() -> String {
  let layer = client().join("node_modules/bmo-ui/shared/layer.json");
  let stated: Value = serde_json::from_str(&std::fs::read_to_string(&layer).unwrap()).unwrap();
  stated["layer"].as_str().unwrap().to_owned()
}

/// The port the server names as it starts answering, where `line` is that line.
pub(crate) fn port_named(line: &str) -> Option<u16> {
  line.strip_prefix("BMO face: http://127.0.0.1:")?.split('/').next()?.parse().ok()
}

impl Drop for Face {
  fn drop(&mut self) {
    if let Some(server) = &mut self.server {
      unsafe {
        libc::kill(-(server.id() as i32), libc::SIGKILL);
      }
      let _ = server.wait();
    }
  }
}

pub(crate) fn default_document() -> Value {
  bmo_face::store::default_document().clone()
}

/// The next frame of an event stream, as text.
pub(crate) async fn frame(body: &mut Incoming) -> String {
  let next = body.frame().await.unwrap().unwrap();
  String::from_utf8_lossy(&next.into_data().unwrap()).into_owned()
}

/// An event stream read to its end, which must be a clean one rather than a cut connection.
pub(crate) async fn read_to_end(body: &mut Incoming) {
  while let Some(next) = body.frame().await {
    next.expect("a stream ended cleanly, not cut");
  }
}
