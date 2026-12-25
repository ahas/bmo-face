//! The server's console face (docs/face.md, 「The console screen」), asked as a console asks it: under its
//! credential and under a key the account service knows.

use axum::http::StatusCode;
use bmo_app_testing::{Account, Check};
use serde_json::{Value, json};

use crate::face::{BEARER, FIXED, Face, TOKEN, default_document, vendored_layer, vendored_release};

#[tokio::test]
async fn the_manifest_reads_through_the_vendored_release_with_the_faces_own_fields_and_layer() {
  let face = Face::new(None, true).await.start().await;
  let (status, manifest) = face.manifest().await;
  assert_eq!(status, 200);

  let read = bmo_console_face::read_manifest(&manifest, &vendored_release())
    .unwrap_or_else(|why| panic!("the manifest does not read: {why}"));
  let declared: Value = serde_json::from_str(FIXED).unwrap();
  for (field, value) in declared.as_object().unwrap() {
    assert_eq!(&read[field], value, "{field}");
  }
  assert_eq!(read["sidebarSection"], "administration");
  assert_eq!(read["layer"], vendored_layer());
}

#[tokio::test]
async fn the_screens_call_needs_the_credential_and_the_administrators_role() {
  let face = Face::new(None, true).await.start().await;
  let path = "/bmo-face/console/faces";

  assert_eq!(face.call("GET", path, &[("owner-role", "member")], "").await.0, 401);
  assert_eq!(
    face
      .call("GET", path, &[("authorization", "Bearer other"), ("owner-role", "member")], "")
      .await
      .0,
    401
  );
  assert_eq!(face.call("GET", path, &[("authorization", BEARER)], "").await.0, 403);
  for role in ["guest", "member"] {
    assert_eq!(
      face.call("GET", path, &[("authorization", BEARER), ("owner-role", role)], "").await.0,
      403,
      "{role}"
    );
  }
  let (status, _, body) = face
    .call("GET", path, &[("authorization", BEARER), ("owner-role", "administrator")], "")
    .await;
  assert_eq!((status, serde_json::from_str::<Value>(&body).unwrap()), (200, default_document()));
}

#[tokio::test]
async fn the_console_credential_is_taken_bare_or_with_the_sk_bmo_prefix() {
  // The installer's face.console as written before the prefix, and as it writes it now.
  let bare = "ab".repeat(32);
  for token in [bare.clone(), format!("sk-bmo-{bare}")] {
    let mut face = Face::new(None, true).await;
    face.token = Some(token.clone());
    let face = face.start().await;
    let bearer = format!("Bearer {token}");
    let headers = [("authorization", bearer.as_str()), ("owner-role", "administrator")];
    assert_eq!(face.call("GET", "/bmo-face/console/faces", &headers, "").await.0, 200, "{token}");
  }
}

#[tokio::test]
async fn the_console_screen_saves_as_the_editor_does_without_a_session_or_this_sites_origin() {
  let face = Face::new(None, true).await.start().await;
  let mut edited = default_document();
  edited["colors"]["body"] = json!("#223344");
  let save = json!({ "document": edited, "basedOn": 0 });
  let console = [
    ("origin", "http://console.test"),
    ("authorization", BEARER),
    ("owner-role", "administrator"),
  ];

  assert_eq!(face.write("PUT", "/bmo-face/console/faces", &save, &[]).await.0, 401);
  assert_eq!(
    face
      .write("PUT", "/bmo-face/console/faces", &save, &[("authorization", BEARER)])
      .await
      .0,
    403
  );

  let (status, _, body) = face.write("PUT", "/bmo-face/console/faces", &save, &console).await;
  assert_eq!(status, 200);
  let saved: Value = serde_json::from_str(&body).unwrap();
  assert_eq!(saved["colors"]["body"], "#223344");
  assert_eq!(face.document().await, saved);

  let (status, _, body) = face.write("PUT", "/bmo-face/console/faces", &save, &console).await;
  assert_eq!(status, 409);
  assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["current"]["savedAt"], saved["savedAt"]);
}

#[tokio::test]
async fn no_bundle_built_is_no_manifest_and_a_bundle_the_console_face_refuses_stops_the_start() {
  let unbuilt = Face::new(None, true).await;
  std::fs::remove_file(unbuilt.root().join("console/bundle.js")).unwrap();
  let unbuilt = unbuilt.start().await;
  assert_eq!(unbuilt.manifest().await.0, 404);
  assert_eq!(unbuilt.call("GET", "/bmo-face/console-manifest", &[], "").await.0, 401);
  assert_eq!(
    unbuilt.call("GET", "/bmo-face/console/faces", &[("authorization", BEARER)], "").await.0,
    404
  );
  assert_eq!(unbuilt.get("/bmo-face/api/faces").await.0, 200);

  let unlayered = Face::new(None, true).await;
  std::fs::remove_file(unlayered.root().join("console/layer.json")).unwrap();
  let said = unlayered.refused().await;
  assert!(said.contains("the console face could not be built"), "{said}");
}

#[tokio::test]
async fn a_server_given_no_token_refuses_every_console_route_and_serves_the_rest() {
  let mut face = Face::new(None, true).await;
  face.token = None;
  let face = face.start().await;

  assert_eq!(face.manifest().await.0, 401);
  assert_eq!(
    face
      .call(
        "GET",
        "/bmo-face/console/faces",
        &[("authorization", BEARER), ("owner-role", "member")],
        ""
      )
      .await
      .0,
    401
  );
  assert_eq!(face.get("/bmo-face/api/faces").await.0, 200);
}

const DOCUMENT_ROUTE: &str = "/bmo-face/console/faces";
const MANIFEST_ROUTE: &str = "/bmo-face/console-manifest";
const KEYS: [(&str, &str); 3] = [("key-web", "web"), ("key-other", "agent-a"), ("key-face", "face")];

/// A face naming a stand-in account service, started once it has declared to it.
async fn keyed_face(account: &Account) -> Face {
  let face = Face::new(None, true).await;
  face.names_account(&account.address);
  let face = face.start().await;
  account.declaration().await;
  face
}

#[tokio::test]
async fn the_console_reads_the_manifest_and_the_document_and_saves_it_under_its_own_key() {
  let account = Account::stand(&KEYS).await;
  let face = keyed_face(&account).await;

  let declared = account.declaration().await;
  assert_eq!(declared.key, "key-face");
  let own: Vec<Value> = bmo_face::admission::designed()
    .unwrap()
    .into_iter()
    .map(|line| json!({ "subject": line.subject, "relation": line.relation, "object": line.object, "why": line.why }))
    .collect();
  assert_eq!(declared.lines, own);

  let save = json!({ "document": default_document(), "basedOn": 0 });
  assert_eq!(face.asked_under("GET", MANIFEST_ROUTE, "key-web", &Value::Null).await, 200);
  assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, "key-web", &Value::Null).await, 200);
  assert_eq!(face.asked_under("PUT", DOCUMENT_ROUTE, "key-web", &save).await, 200);
  let (status, _, _) = face.call("GET", DOCUMENT_ROUTE, &[("authorization", "Bearer key-web")], "").await;
  assert_eq!(status, 403, "a key is held to the manifest's role as the credential is");

  let saved = face.document().await;
  let next = json!({ "document": saved, "basedOn": saved["savedAt"] });
  for key in ["key-other", "key-unknown"] {
    assert_eq!(face.asked_under("GET", MANIFEST_ROUTE, key, &Value::Null).await, 401, "{key}");
    assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, key, &Value::Null).await, 403, "{key}");
    assert_eq!(face.asked_under("PUT", DOCUMENT_ROUTE, key, &next).await, 403, "{key}");
  }
  assert_eq!(face.document().await, saved);

  account.checks();
  assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, TOKEN, &Value::Null).await, 200);
  assert_eq!(account.checks(), [], "the console's credential asks nobody");
  assert_eq!(face.call("GET", DOCUMENT_ROUTE, &[], "").await.0, 401);
}

#[tokio::test]
async fn a_console_route_with_no_bundle_built_takes_the_consoles_key_too() {
  let account = Account::stand(&KEYS).await;
  let face = Face::new(None, true).await;
  face.names_account(&account.address);
  std::fs::remove_file(face.root().join("console/bundle.js")).unwrap();
  let face = face.start().await;
  account.declaration().await;

  assert_eq!(face.asked_under("GET", MANIFEST_ROUTE, "key-web", &Value::Null).await, 404);
  assert_eq!(face.asked_under("GET", MANIFEST_ROUTE, "key-other", &Value::Null).await, 403);
}

#[tokio::test]
async fn the_faces_refused_key_is_left_off_once_and_no_other_answer_is_asked_again() {
  let account = Account::stand(&KEYS).await;
  let face = keyed_face(&account).await;
  let keyed = Check {
    key: "key-web".to_owned(),
    asker: Some("key-face".to_owned()),
  };
  let plain = Check {
    asker: None,
    ..keyed.clone()
  };

  account.answer_keyed(StatusCode::INTERNAL_SERVER_ERROR);
  account.checks();
  assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, "key-web", &Value::Null).await, 503);
  assert!(account.checks().iter().all(|check| *check == keyed), "an unanswered question stands");

  for refusal in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
    account.answer_keyed(refusal);
    account.checks();
    assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, "key-web", &Value::Null).await, 200);
    // The screens' guard asks first and the call's handler after it, each once under the key and once without.
    assert_eq!(
      account.checks(),
      [keyed.clone(), plain.clone(), keyed.clone(), plain.clone()],
      "{refusal}"
    );
  }
}

#[tokio::test]
async fn an_account_service_that_does_not_answer_admits_no_key_and_the_credential_still_passes() {
  let absent = tokio::net::TcpSocket::new_v4().unwrap();
  absent.bind("127.0.0.1:0".parse().unwrap()).unwrap();
  let face = Face::new(None, true).await;
  face.names_account(&format!("http://{}", absent.local_addr().unwrap()));
  let face = face.start().await;

  assert_eq!(face.asked_under("GET", MANIFEST_ROUTE, "key-web", &Value::Null).await, 401);
  assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, "key-web", &Value::Null).await, 503);
  assert_eq!(face.asked_under("GET", DOCUMENT_ROUTE, TOKEN, &Value::Null).await, 200);
}
