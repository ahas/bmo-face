//! The faces a document holds, by the names BMO sends (docs/face.md, 「The faces」): one per emotion a
//! briefing is spoken with, the names the briefing carries as they stand, and one per presence.

/// The emotions BMO speaks a briefing with; one face each. The first is the face every missing one
/// falls back to.
pub const EMOTIONS: [&str; 10] = [
  "neutral",
  "happy",
  "sad",
  "surprised",
  "angry",
  "sleepy",
  "laughing",
  "worried",
  "hurt",
  "straining",
];

/// What BMO is doing, as its presence names it; one face each.
pub const STATES: [&str; 3] = ["writing", "thinking", "idle"];

/// The face every missing face falls back to, which a document must therefore hold.
pub const FALLBACK: &str = EMOTIONS[0];

/// The face shown once BMO has been idle a long stretch.
pub const ASLEEP: &str = EMOTIONS[5];

/// The presence of a BMO at rest, which is also the blank face its rest gives way to.
pub const IDLE: &str = STATES[2];

/// Every face name, the emotions first.
pub fn face_names() -> impl Iterator<Item = &'static str> {
  EMOTIONS.into_iter().chain(STATES)
}

pub fn is_face_name(name: &str) -> bool {
  face_names().any(|known| known == name)
}
