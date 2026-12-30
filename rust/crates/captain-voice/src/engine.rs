//! The speech model itself: transcribe.cpp on the graphics chip.

use std::path::Path;

use transcribe_cpp::{Model, RunOptions, Session};

use crate::worker::{Failure, Recogniser};

struct Engine(Session);

/// Loads the model. The very first time on a machine this took 10 s (12/30), later 0.2 s.
pub fn load(path: &Path) -> Result<Box<dyn Recogniser>, Failure> {
    let session = Model::load(path)
        .and_then(|m| m.session())
        .map_err(|e| Failure::Other(e.to_string()))?;
    Ok(Box::new(Engine(session)))
}

impl Recogniser for Engine {
    fn text(&mut self, sound: &[f32], names: &[String]) -> Result<String, Failure> {
        let options = RunOptions {
            vocabulary: names.to_vec(),
            ..RunOptions::default()
        };
        // A text cut off in the middle is an error too, and is not used: "don't" may be in the
        // missing half.
        match self.0.run(sound, &options) {
            Ok(heard) => Ok(heard.text),
            Err(e) => Err(Failure::Other(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::worker::Said;

    /// `CAPTAIN_VOICE_MODEL=<gguf> CAPTAIN_VOICE_WAVS=<a.wav:b.wav> CAPTAIN_VOICE_NAMES=<a,b>
    /// cargo test --features engine -- --ignored --nocapture`: prints what the model hears.
    #[test]
    #[ignore = "needs the model, 850 MB"]
    fn writes_down_recordings() {
        let model = PathBuf::from(std::env::var("CAPTAIN_VOICE_MODEL").unwrap());
        let names: Vec<String> = std::env::var("CAPTAIN_VOICE_NAMES")
            .unwrap_or_default()
            .split(',')
            .filter(|n| !n.is_empty())
            .map(Into::into)
            .collect();
        for path in std::env::var("CAPTAIN_VOICE_WAVS").unwrap().split(':') {
            let mut voice = crate::hear_tapes(vec![path.into()], model.clone());
            let said = voice.said().unwrap();
            voice.start();
            voice.stop(names.clone());
            let next = || said.recv_timeout(Duration::from_mins(2)).unwrap();
            assert_eq!(next(), Said::Listening);
            let Said::Text(text) = next() else {
                panic!("{path}");
            };
            println!("{path}\t{text}");
            assert!(!text.is_empty());
        }
    }
}
