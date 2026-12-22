//! What a stored document does not hold, taken from the default (docs/face.md, 「Preparing the
//! document」).

use bmo_face_core::check::check;
use bmo_face_core::complete::completed;
use bmo_face_core::default;
use bmo_face_core::names::FALLBACK;
use serde_json::json;

#[test]
fn a_document_of_this_form_is_only_given_what_it_lacks() {
  let mut document = default::document().to_json();
  document["faces"].as_object_mut().unwrap().shift_remove("idle");
  document["faces"][FALLBACK]["marks"] = json!([]);
  let filled = completed(&document);
  assert_eq!(filled["faces"]["idle"], default::document().to_json()["faces"]["idle"]);
  assert_eq!(check(&filled).unwrap().to_json(), default::document().to_json());
  assert_eq!(completed(&json!("not a document")), json!("not a document"));
}

#[test]
fn a_document_of_this_form_is_given_the_tuning_values_it_lacks() {
  let mut document = default::document().to_json();
  document["talk"]["tuning"].as_object_mut().unwrap().shift_remove("glide");
  document["talk"]["tuning"]["rest"] = json!(500);
  let filled = check(&completed(&document)).unwrap();
  assert_eq!(filled.talk.tuning.glide, default::document().talk.tuning.glide);
  assert_eq!(filled.talk.tuning.rest, 500.0);
}

#[test]
fn a_document_is_given_the_idle_values_it_lacks() {
  let mut document = default::document().to_json();
  document.as_object_mut().unwrap().shift_remove("idle");
  assert_eq!(check(&completed(&document)).unwrap().idle, default::document().idle);
  let mut document = default::document().to_json();
  document["idle"] = json!({ "asleep": 3_600 });
  let filled = check(&completed(&document)).unwrap();
  assert_eq!((filled.idle.blank, filled.idle.asleep), (600.0, 3_600.0));
}
