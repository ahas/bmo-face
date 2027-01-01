//! A briefing's sound made ready to speak (docs/face.md, 「Speaking」 and 「The mouth while speaking」):
//! the Ogg Opus voice message demuxed by Symphonia's Ogg reader and decoded by libopus at 48 kHz, the
//! stream's pre-skip and end trimming applied, kept as 16-bit samples to play, and its first channel
//! heard by the core (「Hearing the sound」), as the web display hears it. A sound sounded elsewhere is only
//! heard, as its bytes come: that Ogg Opus, or the WAV a line being made may be.

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use bmo_face_core::hearing::{Heard, Hearing, hear};
use hyper::body::Bytes;
use symphonia_codec_pcm::PcmDecoder;
use symphonia_core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia_core::errors::Error;
use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia_format_ogg::OggReader;
use symphonia_format_riff::WavReader;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::opus::{self, Decoder};

/// A decoded sound, ready to play and to speak with.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
  pub rate: u32,
  pub channels: usize,
  /// Interleaved 16-bit samples.
  pub samples: Vec<i16>,
  /// What the face hears of each frame of the held clock from the first sample, as the core reads it.
  pub heard: Vec<Heard>,
}

impl Sound {
  /// How many samples each channel holds.
  pub fn frames(&self) -> usize {
    self.samples.len() / self.channels.max(1)
  }

  /// How long it plays, in seconds.
  pub fn seconds(&self) -> f64 {
    self.frames() as f64 / f64::from(self.rate)
  }
}

/// A sample as 16 bits, held to the range.
fn quantised(sample: f32) -> i16 {
  (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
}

/// An Ogg Opus stream decoded whole.
pub fn decode(bytes: Vec<u8>) -> Result<Sound, String> {
  let mut first = Vec::new();
  let mut samples = Vec::new();
  let mut channels = 1;
  ogg_opus(Box::new(Cursor::new(bytes)), |count, pcm| {
    channels = count;
    first.extend(pcm.iter().step_by(count).copied());
    samples.extend(pcm.iter().copied().map(quantised));
  })?;
  Ok(Sound {
    rate: opus::RATE,
    channels,
    samples,
    heard: hear(&first, opus::RATE),
  })
}

/// A sound's bytes as they come over the network, read on a thread that may wait: the end of the pieces is
/// the sound's end, and a piece that is an error is the sound cut off.
pub struct Coming {
  pieces: UnboundedReceiver<io::Result<Bytes>>,
  left: Bytes,
}

impl Coming {
  pub fn new(pieces: UnboundedReceiver<io::Result<Bytes>>) -> Coming {
    Coming {
      pieces,
      left: Bytes::new(),
    }
  }
}

impl Read for Coming {
  fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
    while self.left.is_empty() {
      match self.pieces.blocking_recv() {
        Some(piece) => self.left = piece?,
        None => return Ok(0),
      }
    }
    let count = into.len().min(self.left.len());
    into[..count].copy_from_slice(&self.left.split_to(count));
    Ok(count)
  }
}

impl Seek for Coming {
  fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
    Err(io::ErrorKind::Unsupported.into())
  }
}

impl MediaSource for Coming {
  fn is_seekable(&self) -> bool {
    false
  }

  fn byte_len(&self) -> Option<u64> {
    None
  }
}

/// Hears a sound as it comes, of the media type the engine answers it in, telling each further run of
/// frames as it stands.
pub fn hear_coming(kind: &str, coming: Coming, mut tell: impl FnMut(Vec<Heard>)) -> Result<(), String> {
  let mut hearing: Option<Hearing> = None;
  let mut push = |rate: u32, first: &[f32]| {
    let heard = hearing.get_or_insert_with(|| Hearing::new(rate)).push(first);
    if !heard.is_empty() {
      tell(heard);
    }
  };
  if kind.starts_with("audio/wav") {
    wav(Box::new(coming), &mut push)?;
  } else {
    let mut first = Vec::new();
    ogg_opus(Box::new(coming), |channels, pcm| {
      first.clear();
      first.extend(pcm.iter().step_by(channels).copied());
      push(opus::RATE, &first);
    })?;
  }
  if let Some(hearing) = hearing {
    tell(hearing.finish());
  }
  Ok(())
}

/// Each packet of an Ogg Opus stream decoded and trimmed, handed on with its channel count, interleaved.
fn ogg_opus(source: Box<dyn MediaSource>, mut keep: impl FnMut(usize, &[f32])) -> Result<(), String> {
  let source = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
  let mut reader = OggReader::try_new(source, FormatOptions::default())
    .map_err(|fault| format!("the sound is no Ogg stream: {fault}"))?;
  let (track, channels, delay) = reader
    .tracks()
    .iter()
    .find_map(|track| {
      let channels = track.codec_params.as_ref()?.audio()?.channels.as_ref()?.count();
      Some((track.id, channels, track.delay.unwrap_or(0) as usize))
    })
    .ok_or("the Ogg stream holds no Opus track")?;
  let mut decoder = Decoder::new(channels)?;
  let mut pcm = Vec::new();
  // The stream's pre-skip: decoded frames at its start that are no part of the sound.
  let mut skip = delay;
  while let Some(packet) = reader.next_packet().map_err(|fault| format!("the Ogg stream broke: {fault}"))? {
    if packet.track_id != track {
      continue;
    }
    let decoded = decoder.decode(&packet.data, &mut pcm)?;
    let from = (packet.trim_start.get() as usize).max(skip).min(decoded);
    skip -= skip.min(decoded);
    let to = decoded.saturating_sub(packet.trim_end.get() as usize).max(from);
    keep(channels, &pcm[from * channels..to * channels]);
  }
  Ok(())
}

/// Each packet of a WAV decoded, its first channel handed on with its rate. One being made names no length,
/// so its end is where its bytes end.
fn wav(source: Box<dyn MediaSource>, keep: &mut impl FnMut(u32, &[f32])) -> Result<(), String> {
  let broke = |fault: Error| format!("the WAV broke: {fault}");
  let source = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
  let mut reader = WavReader::try_new(source, FormatOptions::default()).map_err(broke)?;
  let params = reader
    .tracks()
    .iter()
    .find_map(|track| track.codec_params.as_ref()?.audio().cloned())
    .ok_or("the WAV holds no sound")?;
  let rate = params.sample_rate.ok_or("the WAV names no rate")?;
  let mut decoder = PcmDecoder::try_new(&params, &AudioDecoderOptions::default()).map_err(broke)?;
  let mut pcm: Vec<f32> = Vec::new();
  let mut first = Vec::new();
  loop {
    let packet = match reader.next_packet() {
      Ok(Some(packet)) => packet,
      Ok(None) => return Ok(()),
      Err(Error::IoError(fault)) if fault.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
      Err(fault) => return Err(broke(fault)),
    };
    let decoded = decoder.decode(&packet).map_err(broke)?;
    let channels = decoded.spec().channels().count();
    decoded.copy_to_vec_interleaved(&mut pcm);
    first.clear();
    first.extend(pcm.iter().step_by(channels).copied());
    keep(rate, &first);
  }
}
