//! A briefing's sound made ready (docs/face.md, 「Speaking」): an Ogg Opus stream decoded with its
//! trimming, and its first channel heard by the core.

use bmo_face_core::clock::FPS;
use bmo_face_core::hearing::{Heard, hear};
use bmo_face_displayer::alsa;
use bmo_face_displayer::sound::{Coming, decode, hear_coming};
use hyper::body::Bytes;
use tokio::sync::mpsc::unbounded_channel;

const RATE: u32 = 48_000;
const FIXTURE: &[u8] = include_bytes!("fixtures/tone-then-silence.ogg");

#[test]
fn an_ogg_opus_sound_is_decoded_trimmed_and_heard_by_the_core() {
  let sound = decode(FIXTURE.to_vec()).expect("the fixture decodes");
  assert_eq!((sound.rate, sound.channels), (RATE, 1));
  // One second exactly, the encoder's pre-skip and end padding trimmed away.
  assert_eq!(sound.frames(), RATE as usize);
  // What is heard is the core's hearing of the samples kept, a reading a frame of the held clock.
  let first: Vec<f32> =
    sound.samples.iter().map(|sample| f32::from(*sample) / f32::from(i16::MAX)).collect();
  assert_eq!(sound.heard.len(), FPS.ceil() as usize);
  assert_eq!(sound.heard.len(), hear(&first, RATE).len());
  // The tone, a sine at a sixteenth of the full scale, then silence.
  let tone = 20.0 * (1.0 / 16.0 / 2.0_f64.sqrt()).log10();
  assert!(
    sound.heard[2..10].iter().all(|frame| (frame.level - tone).abs() < 0.5),
    "{:?}",
    &sound.heard[2..10]
  );
  assert!(sound.heard[15..].iter().all(|frame| frame.level < -60.0));
}

#[test]
fn what_is_not_an_ogg_stream_is_refused() {
  assert!(decode(b"not a sound".to_vec()).is_err());
}

// The testbed tells a missing library on a runner by these words.
#[test]
fn a_library_that_is_not_there_is_said_in_the_loader_s_words() {
  // SAFETY: no library stands under this name, so nothing is run.
  let said = unsafe { alsa::library("libno-such.so.1") }.expect_err("nothing is loaded");
  assert!(said.contains("cannot open shared object file"), "{said}");
}

/// A sound heard from `bytes` fed in small pieces, as it comes while it is made.
fn heard_coming(kind: &str, bytes: &[u8]) -> Vec<Heard> {
  let (pieces, coming) = unbounded_channel();
  for piece in bytes.chunks(97) {
    pieces.send(Ok(Bytes::copy_from_slice(piece))).expect("listened to");
  }
  drop(pieces);
  let mut heard = Vec::new();
  hear_coming(kind, Coming::new(coming), |more| heard.extend(more)).expect("heard");
  heard
}

#[test]
fn a_sound_that_comes_in_pieces_is_heard_as_it_is_whole() {
  assert_eq!(heard_coming("audio/ogg", FIXTURE), decode(FIXTURE.to_vec()).expect("decodes").heard);

  // A WAV being made names the largest sizes there are for its own and its data's.
  let samples: Vec<i16> = (0..24_000_u32).map(|at| if at % 60 < 30 { 2_000 } else { -2_000 }).collect();
  let mut wav = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
  wav.extend(24_000_u32.to_le_bytes());
  wav.extend(48_000_u32.to_le_bytes());
  wav.extend(b"\x02\0\x10\0data\xff\xff\xff\xff");
  wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
  let first: Vec<f32> = samples.iter().map(|sample| f32::from(*sample) / 32_768.0).collect();
  let whole = hear(&first, 24_000);
  let heard = heard_coming("audio/wav", &wav);
  // At most the last packet, some 48 ms, is not read.
  assert!(heard.len() + 2 >= whole.len(), "{} of {}", heard.len(), whole.len());
  assert_eq!(heard[..heard.len() - 2], whole[..heard.len() - 2]);
}

#[test]
fn a_sound_cut_off_is_told_as_broken() {
  for (kind, bytes) in
    [("audio/ogg", &FIXTURE[..FIXTURE.len() / 2]), ("audio/wav", b"RIFF\xff\xff".as_slice())]
  {
    let (pieces, coming) = unbounded_channel();
    pieces.send(Ok(Bytes::copy_from_slice(bytes))).expect("listened to");
    pieces.send(Err(std::io::ErrorKind::ConnectionReset.into())).expect("listened to");
    assert!(hear_coming(kind, Coming::new(coming), |_| {}).is_err(), "{kind}");
  }
}
