//! Giving a stored document what it does not hold from the default (docs/face.md, 「Preparing the
//! document」).

use serde_json::{Map, Value};

use crate::default;
use crate::document::FORM;

/// A document of this form given the default's faces, colours, tuning and `idle` values it lacks. What
/// is no document of this form is handed back untouched, for the check to refuse.
pub fn completed(value: &Value) -> Value {
  let Some(document) = value
    .as_object()
    .filter(|document| document.get("form").and_then(Value::as_u64) == Some(FORM))
  else {
    return value.clone();
  };
  let defaults = default::document().to_json();
  let mut completed = document.clone();

  // Faces or an `idle` that are no object stay as they are, for the check to refuse.
  if let Some(Value::Object(held)) = document.get("faces") {
    completed.insert("faces".into(), Value::Object(overlaid(&defaults["faces"], held)));
  }
  let colors = document.get("colors").and_then(Value::as_object).cloned().unwrap_or_default();
  completed.insert("colors".into(), Value::Object(overlaid(&defaults["colors"], &colors)));
  if let Some(Value::Object(talk)) = document.get("talk") {
    completed.insert("talk".into(), Value::Object(tuned(talk, &defaults["talk"]["tuning"])));
  }
  let idle = match document.get("idle") {
    Some(Value::Object(held)) => Value::Object(overlaid(&defaults["idle"], held)),
    Some(other) => other.clone(),
    None => defaults["idle"].clone(),
  };
  completed.insert("idle".into(), idle);
  Value::Object(completed)
}

/// The default's values with every value held laid over them.
fn overlaid(defaults: &Value, held: &Map<String, Value>) -> Map<String, Value> {
  let mut values = defaults.as_object().cloned().unwrap_or_default();
  for (key, value) in held {
    values.insert(key.clone(), value.clone());
  }
  values
}

/// A talking set given the tuning values it lacks from the default's.
fn tuned(talk: &Map<String, Value>, defaults: &Value) -> Map<String, Value> {
  let mut talk = talk.clone();
  if let Some(Value::Object(held)) = talk.get("tuning") {
    let tuning = overlaid(defaults, held);
    talk.insert("tuning".into(), Value::Object(tuning));
  }
  talk
}
