//! The face server the unit `bmo-face` runs (docs/face.md, 「The server」), configured by its
//! environment over the install-written `env/face.env`: `BMO_FACE_DATA`, `BMO_FACE_PORT`,
//! `BMO_FACE_STATIC`, `BMO_FACE_CONSOLE`, `BMO_FACE_TOKEN`, BMO's archive, `BMO_CONSOLE_URL` and
//! `BMO_FACE_DRAIN_MS`, and drained when asked to stop. Started as `bmo-face address`, `health` or
//! `console-reach`, it answers the deployment's question from the same settings and serves nothing.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bmo_face::accounts::{Accounts, archive_place};
use bmo_face::admission::{Account, Admission, designed};
use bmo_face::console::Console;
use bmo_face::handler::{Face, KEEP, PREFIX, router};
use bmo_face::health;
use bmo_face::login::EditorLogin;
use bmo_face::settings::Settings;
use bmo_face::stop::{DRAIN, drain};
use bmo_face::store::{FaceStore, Preparation};
use tokio::net::TcpListener;

fn now() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .expect("the system clock stands after 1970")
    .as_millis() as u64
}

// A folder the screen's build writes beside the binary's project: `<project>/bin/bmo-face` serves
// `<project>/client/.output/public` and `<project>/client/.output/console`. Refused where the binary's
// own path does not read or stands in no project, so the setting `variable` must name the folder.
fn own_output(folder: &str, variable: &str) -> Result<PathBuf, String> {
  let exe = std::env::current_exe()
    .map_err(|why| format!("{variable} is not set and the binary's own path does not read: {why}"))?;
  let project = exe.parent().and_then(Path::parent).ok_or_else(|| {
    format!("{variable} is not set and the binary at {} stands in no project", exe.display())
  })?;
  Ok(project.join("client/.output").join(folder))
}

// A count of milliseconds the setting `variable` names, else `unset`; a value that is no such count is
// refused.
fn milliseconds(named: Option<String>, variable: &str, unset: Duration) -> Result<Duration, String> {
  match named {
    Some(ms) => ms
      .parse()
      .map(Duration::from_millis)
      .map_err(|_| format!("{variable} is not a count of milliseconds: {ms}")),
    None => Ok(unset),
  }
}

fn main() -> ExitCode {
  // `tool` is the tool host's one call; every other start reads the settings.
  if std::env::args().nth(1).as_deref() == Some("tool") {
    return bmo_face::tool::run();
  }
  let settings = match Settings::load() {
    Ok(settings) => settings,
    Err(why) => {
      eprintln!("bmo-face: the settings could not be read: {why}");
      return ExitCode::FAILURE;
    }
  };
  let command = std::env::args().nth(1);

  // The deployment's three questions, each answered from the settings the server reads.
  match command.as_deref() {
    Some("address") => {
      return match health::address(&settings) {
        Ok(address) => {
          println!("{address}");
          ExitCode::SUCCESS
        }
        Err(why) => {
          eprintln!("bmo-face: {why}");
          ExitCode::FAILURE
        }
      };
    }
    Some("console-reach") => {
      return match health::console_reach(&settings) {
        Ok(reach) => {
          println!("{reach}");
          ExitCode::SUCCESS
        }
        Err(why) => {
          eprintln!("bmo-face: {why}");
          ExitCode::FAILURE
        }
      };
    }
    _ => {}
  }

  tokio::runtime::Runtime::new().map_or_else(
    |why| {
      eprintln!("bmo-face: the runtime could not be started: {why}");
      ExitCode::FAILURE
    },
    |runtime| match command.as_deref() {
      Some("health") => runtime.block_on(ready(&settings)),
      _ => runtime.block_on(serve(settings)),
    },
  )
}

async fn ready(settings: &Settings) -> ExitCode {
  let address = match health::address(settings) {
    Ok(address) => address,
    Err(why) => {
      eprintln!("bmo-face: {why}");
      return ExitCode::FAILURE;
    }
  };
  match health::ready(&address).await {
    Ok(()) => {
      println!("bmo-face: ready at {address}/");
      ExitCode::SUCCESS
    }
    Err(why) => {
      eprintln!("bmo-face: not ready: {why}");
      ExitCode::FAILURE
    }
  }
}

async fn serve(settings: Settings) -> ExitCode {
  match configured(&settings) {
    Ok(served) => run(served).await,
    Err(why) => {
      eprintln!("bmo-face: {why}");
      ExitCode::FAILURE
    }
  }
}

/// What the server is set to serve, read whole before anything is opened.
struct Served {
  root: PathBuf,
  port: u16,
  static_dir: PathBuf,
  console_dir: PathBuf,
  token: Option<String>,
  account: Option<Account>,
  console_url: String,
  keep: Duration,
  deadline: Duration,
  place: String,
}

/// The settings the server starts on; one that is missing or does not read stops the start, named.
fn configured(settings: &Settings) -> Result<Served, String> {
  let named = |variable: &str| settings.named(variable);
  let root = match named("BMO_FACE_DATA") {
    Some(root) => PathBuf::from(root),
    None => settings
      .home()
      .map_err(|why| format!("BMO_FACE_DATA is not set and {why}"))?
      .join(".local/share/bmo-face"),
  };
  let static_dir = match named("BMO_FACE_STATIC") {
    Some(dir) => PathBuf::from(dir),
    None => own_output("public", "BMO_FACE_STATIC")?,
  };
  let console_dir = match named("BMO_FACE_CONSOLE") {
    Some(dir) => PathBuf::from(dir),
    None => own_output("console", "BMO_FACE_CONSOLE")?,
  };
  let keep = milliseconds(named("BMO_FACE_KEEP_MS"), "BMO_FACE_KEEP_MS", KEEP)?;
  if keep.is_zero() {
    return Err("BMO_FACE_KEEP_MS is nought: the keep frame needs a beat".to_owned());
  }
  Ok(Served {
    root,
    port: settings.port()?,
    static_dir,
    console_dir,
    token: named("BMO_FACE_TOKEN"),
    account: Account::of(settings)?,
    console_url: named("BMO_CONSOLE_URL")
      .ok_or("BMO_CONSOLE_URL is not set: the console the listener routes pass through to")?,
    keep,
    deadline: milliseconds(named("BMO_FACE_DRAIN_MS"), "BMO_FACE_DRAIN_MS", DRAIN)?,
    place: archive_place(named, || settings.home())
      .map_err(|why| format!("BMO's archive cannot be found: {why}"))?,
  })
}

async fn run(served: Served) -> ExitCode {
  let Served {
    root,
    port,
    static_dir,
    console_dir,
    token,
    account,
    console_url,
    keep,
    deadline,
    place,
  } = served;
  let admission = match designed() {
    Ok(lines) => Admission::new(account.clone(), lines),
    Err(why) => {
      eprintln!("bmo-face: {why}");
      return ExitCode::FAILURE;
    }
  };
  let console = match Console::new(&console_dir, token, admission.clone()) {
    Ok(console) => console,
    Err(fault) => {
      eprintln!("bmo-face: the console face could not be built from {}: {fault}", console_dir.display());
      return ExitCode::FAILURE;
    }
  };

  if let Err(fault) = std::fs::create_dir_all(&root) {
    eprintln!("bmo-face: {} could not be made: {fault}", root.display());
    return ExitCode::FAILURE;
  }

  // The document is made right once, here, before the server answers anything; after this a read
  // only reads.
  let store = FaceStore::new(root.clone(), now);
  match store.prepare() {
    Ok(Preparation::Kept) => {}
    Ok(Preparation::Created) => println!("bmo-face: expression document missing; the default was written"),
    Ok(Preparation::Default) => {
      println!(
        "bmo-face: expression document never saved from the editor; the default drawn now was written"
      )
    }
    Ok(Preparation::Upgraded) => println!(
      "bmo-face: expression document of the point-and-ellipse shape, or without a face the default draws; it was brought up to this shape and written with its version kept"
    ),
    Err(fault) => {
      eprintln!("bmo-face: the expression document could not be prepared: {fault}");
      return ExitCode::FAILURE;
    }
  }

  let accounts = match Accounts::at(&place) {
    Ok(accounts) => accounts,
    Err(fault) => {
      eprintln!("bmo-face: BMO's accounts at {place} could not be opened: {fault}");
      return ExitCode::FAILURE;
    }
  };
  let login = match EditorLogin::open(&root, accounts, now).await {
    Ok(login) => login,
    Err(fault) => {
      eprintln!("bmo-face: the session database could not be opened: {fault}");
      return ExitCode::FAILURE;
    }
  };
  let face = Arc::new(Face::new(store, login, static_dir, console_url.clone(), keep, console, admission));

  let listener = match TcpListener::bind(("127.0.0.1", port)).await {
    Ok(listener) => listener,
    Err(fault) => {
      eprintln!("bmo-face: 127.0.0.1:{port} could not be listened on: {fault}");
      return ExitCode::FAILURE;
    }
  };
  // The stopping signals are heard before the port is named, so a stop sent from then on drains.
  let stop = face.stop.clone();
  tokio::spawn(stop.clone().on_signal());
  // A port of 0 is one the system chooses, named here as the server starts answering.
  let port = match listener.local_addr() {
    Ok(at) => at.port(),
    Err(fault) => {
      eprintln!("bmo-face: the address listened on does not read: {fault}");
      return ExitCode::FAILURE;
    }
  };
  println!("BMO face: http://127.0.0.1:{port}{PREFIX}/ (BMO at {console_url})");
  if let Some(account) = &account {
    account.declare_in_background();
  }
  let app = router(face).into_make_service_with_connect_info::<SocketAddr>();
  match drain(listener, app, stop, deadline).await {
    Ok(()) => ExitCode::SUCCESS,
    Err(fault) => {
      eprintln!("bmo-face: {fault}");
      ExitCode::FAILURE
    }
  }
}
