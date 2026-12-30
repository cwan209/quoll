//! Recordings in place of the microphone, for tests and for showing the app on a machine whose
//! microphone is nobody's business.

use std::path::Path;
use std::time::Instant;

use crate::sound;
use crate::worker::{Failure, Recording};

struct Tape {
    sound: Vec<f32>,
    since: Instant,
}

impl Recording for Tape {
    fn started(&self) -> bool {
        true
    }
    /// It plays as fast as it was spoken.
    fn since(&self, from: usize) -> Vec<f32> {
        let ms = usize::try_from(self.since.elapsed().as_millis()).unwrap_or(usize::MAX);
        let played = ms.saturating_mul(sound::RATE as usize / 1000);
        let upto = played.min(self.sound.len());
        self.sound.get(from..upto).unwrap_or_default().to_vec()
    }
    fn finish(self: Box<Self>) -> Vec<f32> {
        self.sound
    }
}

/// A file as macOS's `say --data-format=LEI16@16000` writes it: 16 bit, one channel, 16 kHz.
pub fn open(wav: &Path) -> Result<Box<dyn Recording>, Failure> {
    let bytes = std::fs::read(wav).map_err(|e| Failure::Other(e.to_string()))?;
    Ok(Box::new(Tape {
        sound: samples(&bytes),
        since: Instant::now(),
    }))
}

fn samples(wav: &[u8]) -> Vec<f32> {
    let at = wav.windows(4).position(|w| w == b"data");
    let sound = at.and_then(|at| wav.get(at + 8..)).unwrap_or_default();
    let pairs = sound.as_chunks::<2>().0.iter();
    pairs
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file_is_read_after_its_header() {
        let mut wav = b"RIFF....WAVEfmt ................data....".to_vec();
        wav.extend(16_384_i16.to_le_bytes());
        wav.extend((-32_768_i16).to_le_bytes());
        assert_eq!(samples(&wav), [0.5, -1.]);
        assert!(samples(b"not one").is_empty());
    }
}
