//! The face the displayer holds, told what is heard (docs/face.md, 「What it hears」 and 「Speaking」):
//! which face stands, which briefing plays and which waits, the stops, when the first sample is heard,
//! and the document taken.

use std::time::{Duration, Instant};

use bmo_face_core::clock::FPS;
use bmo_face_core::hearing::{BANDS, Heard};
use bmo_face_core::names::{ASLEEP, EMOTIONS, FALLBACK, IDLE};
use bmo_face_core::talk::LEAD;
use bmo_face_displayer::face::Face;
use bmo_face_displayer::listener::{Briefing, Played, Showing};
use serde_json::json;

/// The engine's clock now, in milliseconds.
const NOW: f64 = 1_800_000_000_000.0;

fn briefing(id: i64, chat_id: i64, face: &str, ended_at: f64) -> Briefing {
  Briefing {
    id,
    chat_id,
    played: Played::Summary,
    asked_by: None,
    face: Showing::Face(face.to_owned()),
    ended_at,
  }
}

/// A sound `frames` long, every frame of it heard as a steady voice at −20 dBFS.
fn voice(frames: usize) -> Vec<Heard> {
  let steady = Heard {
    level: -20.0,
    bands: [-30.0; BANDS],
    centroid: 700.0,
    flux: 0.0,
    voiced: true,
  };
  vec![steady; frames]
}

fn frame() -> Duration {
  Duration::from_secs_f64(1.0 / FPS)
}

/// The briefing a play speaks, by its id.
fn spoken(face: &Face, play: u64) -> Option<i64> {
  face.briefing_of(play).map(|briefing| briefing.id)
}

#[test]
fn a_fresh_briefing_plays_once_and_a_late_one_not_at_all() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  assert_eq!(face.briefing(briefing(9, 1, EMOTIONS[1], NOW - 120_001.0), NOW), None, "late");
  let play = face.briefing(briefing(10, 1, EMOTIONS[1], NOW - 5_000.0), NOW).expect("fresh");
  assert_eq!(spoken(&face, play), Some(10));
  face.ended(play, origin);
  assert_eq!(face.briefing(briefing(10, 1, EMOTIONS[1], NOW), NOW), None, "heard before");
}

#[test]
fn a_briefing_heard_while_another_speaks_waits_and_follows_it() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let first = face.briefing(briefing(10, 1, EMOTIONS[1], NOW), NOW).expect("fresh");
  assert_eq!(face.briefing(briefing(11, 1, EMOTIONS[2], NOW), NOW), None, "waits");
  assert_eq!(face.briefing(briefing(12, 2, EMOTIONS[3], NOW), NOW), None, "waits");
  assert_eq!(face.waiting(), [11, 12]);
  assert_eq!(spoken(&face, first), Some(10), "the first still speaks");
  let second = face.ended(first, origin).expect("the next follows");
  assert_eq!(spoken(&face, second), Some(11));
  assert_eq!(face.ended(first, origin), None, "a play already ended ends nothing more");
  let third = face.ended(second, origin).expect("the last follows");
  assert_eq!(spoken(&face, third), Some(12));
  assert_eq!(face.ended(third, origin), None);
}

#[test]
fn the_sound_is_heard_the_lead_after_the_next_frame_or_later_where_the_device_needs() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let id = face.briefing(briefing(10, 1, EMOTIONS[2], NOW), NOW).expect("fresh");
  let at = origin + Duration::from_secs(3);
  let target = face.speak(id, voice(48), 0.0, at).expect("still the one to speak");
  let ahead = target - at;
  assert!(ahead > frame() * LEAD as u32 && ahead <= frame() * (LEAD as u32 + 1), "{ahead:?}");
  assert_eq!(face.face_at(target), EMOTIONS[2]);

  face.briefing(briefing(11, 1, EMOTIONS[3], NOW), NOW);
  let id = face.ended(id, at).expect("the next follows");
  let target = face.speak(id, voice(48), 0.5, at).expect("still the one to speak");
  assert!(target - at >= Duration::from_millis(500), "the device's delay is waited out");
}

#[test]
fn a_stop_silences_its_room_and_what_of_it_ended_before() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let id = face.briefing(briefing(10, 1, EMOTIONS[1], NOW - 1_000.0), NOW).expect("fresh");
  face.speak(id, voice(480), 0.0, origin);
  face.briefing(briefing(11, 1, EMOTIONS[1], NOW - 900.0), NOW);
  face.briefing(briefing(12, 2, EMOTIONS[1], NOW - 800.0), NOW);

  // Another room's stop leaves this room's briefings.
  assert_eq!(face.silence(Some(9), NOW - 500.0, NOW, origin), None);
  assert_eq!(spoken(&face, id), Some(10));

  // The room's stop ends the one speaking and takes away the one of it waiting; the other room's follows.
  let next = face.silence(Some(1), NOW - 500.0, NOW, origin).expect("the other room's follows");
  assert_eq!(spoken(&face, id), None);
  assert_eq!(face.speak(id, voice(48), 0.0, origin), None, "a play given up speaks nothing");
  assert_eq!(spoken(&face, next), Some(12));
  assert!(face.waiting().is_empty());

  // A briefing of the room that ended before its stop is never spoken; one that ended after it is.
  face.ended(next, origin);
  assert_eq!(
    face.briefing(briefing(13, 1, EMOTIONS[1], NOW - 600.0), NOW),
    None,
    "ended before the stop"
  );
  assert!(
    face.briefing(briefing(14, 1, EMOTIONS[1], NOW - 400.0), NOW).is_some(),
    "ended after it"
  );
}

#[test]
fn a_stop_of_every_room_silences_them_all() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let id = face.briefing(briefing(10, 1, EMOTIONS[1], NOW - 1_000.0), NOW).expect("fresh");
  face.briefing(briefing(11, 2, EMOTIONS[1], NOW - 900.0), NOW);
  assert_eq!(face.silence(None, NOW - 500.0, NOW, origin), None);
  assert_eq!(spoken(&face, id), None);
  assert!(face.waiting().is_empty());
  assert_eq!(
    face.briefing(briefing(12, 3, EMOTIONS[1], NOW - 600.0), NOW),
    None,
    "ended before the stop"
  );
}

#[test]
fn a_sleeping_face_speaks_with_the_briefings_face() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let at = origin + Duration::from_secs(31 * 60);
  assert_eq!(face.face_at(at), ASLEEP);
  let id = face.briefing(briefing(10, 1, EMOTIONS[1], NOW), NOW).expect("fresh");
  let target = face.speak(id, voice(48), 0.0, at).expect("still the one to speak");
  assert_eq!(face.face_at(target), EMOTIONS[1]);
}

#[test]
fn a_briefing_naming_an_unknown_emotion_leaves_the_face_as_it_stands() {
  let origin = Instant::now();
  let mut face = Face::new(1, origin, None);
  let at = origin + Duration::from_secs(11 * 60);
  assert_eq!(face.face_at(at), IDLE);
  let mut unknown = briefing(10, 1, FALLBACK, NOW);
  unknown.face = Showing::Unknown("excited".to_owned());
  let id = face.briefing(unknown, NOW).expect("fresh");
  let target = face.speak(id, voice(48), 0.0, at).expect("still the one to speak");
  assert_eq!(face.face_at(target), IDLE);
}

/// A briefing `agent` asked for.
fn asked(id: i64, face: &str, agent: Option<&str>) -> Briefing {
  Briefing {
    asked_by: agent.map(str::to_owned),
    ..briefing(id, 1, face, NOW)
  }
}

/// Holds two faces to the same drawing at every frame of a stretch.
fn assert_alike(one: &mut Face, other: &mut Face, from: Instant, frames: u32) {
  for step in 0..frames {
    let at = from + frame() * step;
    assert_eq!(one.drawing(at), other.drawing(at), "frame {step}");
  }
}

#[test]
fn another_agents_line_is_timed_and_leaves_the_face_as_it_was() {
  let origin = Instant::now();
  let agent = Some("agent-a".to_owned());
  let mut quiet = Face::new(1, origin, agent.clone());
  let mut face = Face::new(1, origin, agent);

  // Each line starts past the frames the one before drew, since the clock never goes back.
  for (briefing_id, asker, seconds) in [(10, Some("agent-b"), 1), (11, None, 10)] {
    let at = origin + Duration::from_secs(seconds);
    let id = face.briefing(asked(briefing_id, EMOTIONS[1], asker), NOW).expect("fresh");
    let target = face.speak(id, voice(48), 0.0, at).expect("its sound is still timed");
    assert!(target > at);
    assert_alike(&mut quiet, &mut face, at, 60);
    let ended = at + frame() * 60;
    face.ended(id, ended);
    assert_alike(&mut quiet, &mut face, ended, 60);
  }

  // The agent's own line moves it, and another's in the moments after leaves it as it then stands.
  let at = origin + Duration::from_secs(20);
  for face in [&mut quiet, &mut face] {
    let id = face.briefing(asked(12, EMOTIONS[2], Some("agent-a")), NOW).expect("fresh");
    face.speak(id, voice(48), 0.0, at).expect("still the one to speak");
    face.ended(id, at + frame() * 60);
  }
  let after = at + frame() * 61;
  let id = face.briefing(asked(13, EMOTIONS[3], Some("agent-b")), NOW).expect("fresh");
  face.speak(id, voice(24), 0.0, after).expect("still the one to speak");
  assert_alike(&mut quiet, &mut face, after, 30);
  face.ended(id, after + frame() * 30);
  assert_alike(&mut quiet, &mut face, after + frame() * 30, 60);
}

#[test]
fn the_agents_own_line_follows_anothers_and_shows_its_face() {
  let origin = Instant::now();
  let agent = Some("agent-a".to_owned());
  let mut quiet = Face::new(1, origin, agent.clone());
  let mut face = Face::new(1, origin, agent);
  let other = face.briefing(asked(10, EMOTIONS[1], Some("agent-b")), NOW).expect("fresh");
  face.speak(other, voice(48), 0.0, origin).expect("timed");
  assert_eq!(face.briefing(asked(11, EMOTIONS[2], Some("agent-a")), NOW), None, "waits");
  let ended = origin + frame() * 60;
  let own = face.ended(other, ended).expect("the agent's own follows");
  let target = face.speak(own, voice(48), 0.0, ended).expect("still the one to speak");
  assert_eq!(face.face_at(target), EMOTIONS[2]);
  assert_ne!(face.drawing(target), quiet.drawing(target));
}

#[test]
fn a_document_is_taken_only_when_the_check_passes_it_and_it_names_its_version() {
  let mut face = Face::new(1, Instant::now(), None);
  let mut document = bmo_face_core::default::document().to_json();
  assert!(face.document(&document).is_err(), "no version");
  document["savedAt"] = json!(5);
  face.document(&document).expect("taken");
  assert_eq!(face.saved_at(), Some(5.0));
  let mut broken = document.clone();
  broken["form"] = json!(99);
  broken["savedAt"] = json!(6);
  assert!(face.document(&broken).is_err());
  assert_eq!(face.saved_at(), Some(5.0), "the one drawn stays");
}
