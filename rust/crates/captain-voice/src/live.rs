//! The words while they are still being said. The model takes only whole recordings, so what was said
//! so far is written down again and again; what is long past is settled and not listened to again.

use std::time::{Duration, Instant};

use crate::sound;
use crate::spoken;
use crate::worker::{Failure, Recording};

/// New sound worth another look: about two words.
const NEW: usize = sound::RATE as usize / 2;
/// The first look waits longer: out of three quarters of a second the model once made up the names it
/// was given (Mac mini, 12/30).
const FIRST: usize = sound::RATE as usize * 4 / 5;
/// With more than this unsettled, a look takes longer than the words may lag behind.
const LONG: usize = sound::RATE as usize * 12;
/// A longer recording is not heard once more from its beginning: a minute took 4.4 s.
const TOO_LONG: usize = sound::RATE as usize * 20;

#[derive(Default)]
pub struct Live {
    /// The text of everything before `from`.
    settled: String,
    from: usize,
    /// How much there was after `from` at the last look.
    seen: usize,
    told: String,
    rests: Option<Instant>,
}

impl Live {
    /// The words so far, when there are new ones. `text` writes a piece of sound down.
    pub fn look(
        &mut self,
        recording: &dyn Recording,
        mut text: impl FnMut(&[f32]) -> Result<String, Failure>,
    ) -> Option<String> {
        if self.rests.is_some_and(|until| Instant::now() < until) {
            return None;
        }
        let mut sound = recording.since(self.from);
        let new = if self.told.is_empty() { FIRST } else { NEW };
        if sound.len() < self.seen + new || sound::worth(&sound) != sound::Worth::Speech {
            return None;
        }
        let began = Instant::now();
        // What fails here fails again, and is told, when the whole recording is written down.
        if sound.len() > LONG {
            let cut = sound::quietest(&sound);
            let head = text(sound.get(..cut)?).ok()?;
            self.settled = spoken::join(&self.settled, &head);
            self.from += cut;
            sound.drain(..cut);
        }
        self.seen = sound.len();
        let tail = text(&sound).ok()?;
        // The model ends every piece as a sentence; this one goes on.
        let tail = spoken::unfinished(tail.trim_end_matches(['.', '。', ',', '，', '…']));
        let all = spoken::join(&self.settled, &tail);
        // As long as it worked: the end of the recording may come and must not wait behind this.
        self.rests = Some(Instant::now() + began.elapsed().min(Duration::from_secs(1)));
        if all.is_empty() || all == self.told {
            return None;
        }
        self.told.clone_from(&all);
        Some(all)
    }

    /// The final text of the whole recording.
    pub fn end(
        &self,
        sound: &[f32],
        mut text: impl FnMut(&[f32]) -> Result<String, Failure>,
    ) -> Result<String, Failure> {
        match sound.get(self.from..) {
            Some(rest) if self.from > 0 && sound.len() > TOO_LONG => {
                let rest = match sound::worth(rest) {
                    sound::Worth::Speech => text(rest)?,
                    _ => String::new(),
                };
                Ok(spoken::join(&self.settled, &rest))
            }
            _ => text(sound),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Grows(Vec<f32>);

    impl Recording for Grows {
        fn started(&self) -> bool {
            true
        }
        fn since(&self, from: usize) -> Vec<f32> {
            self.0[from..].to_vec()
        }
        fn finish(self: Box<Self>) -> Vec<f32> {
            self.0
        }
    }

    const SECOND: usize = sound::RATE as usize;

    fn look(live: &mut Live, tape: &Grows, says: &str) -> Option<String> {
        live.rests = None;
        live.look(tape, |_| Ok(says.into()))
    }

    #[test]
    fn words_are_told_as_they_come_and_only_when_they_change() {
        let mut live = Live::default();
        let mut tape = Grows(vec![0.1; SECOND]);
        assert_eq!(look(&mut live, &tape, "先别。").as_deref(), Some("先别"));
        assert_eq!(look(&mut live, &tape, "x"), None, "no new sound");
        tape.0.extend(vec![0.1; SECOND]);
        assert_eq!(look(&mut live, &tape, "先别"), None, "the same words");
        tape.0.extend(vec![0.1; SECOND]);
        let now = look(&mut live, &tape, "先别合并");
        assert_eq!(now.as_deref(), Some("先别合并"));
    }

    #[test]
    fn what_is_long_past_is_settled_at_a_pause() {
        let mut live = Live::default();
        let mut tape = Grows(vec![0.1; 13 * SECOND]);
        tape.0[8 * SECOND..9 * SECOND].fill(0.001);
        let mut pieces = Vec::new();
        let all = live.look(&tape, |s| {
            pieces.push(s.len());
            Ok(if pieces.len() == 1 {
                "Do this."
            } else {
                "Then that."
            }
            .into())
        });
        assert_eq!(all.as_deref(), Some("Do this. Then that"));
        assert!((8 * SECOND..=9 * SECOND).contains(&pieces[0]));
        assert_eq!(pieces[0] + pieces[1], 13 * SECOND);
        tape.0.extend(vec![0.1; SECOND]);
        let next = look(&mut live, &tape, "Then that one.");
        assert_eq!(next.as_deref(), Some("Do this. Then that one"));
    }

    #[test]
    fn only_a_long_recording_ends_with_what_was_settled() {
        let live = Live {
            settled: "One.".into(),
            from: 8 * SECOND,
            ..Live::default()
        };
        let end = |seconds: usize| {
            let mut heard = 0;
            let text = live.end(&vec![0.1; seconds * SECOND], |s| {
                heard = s.len() / SECOND;
                Ok("Two.".into())
            });
            (text.unwrap(), heard)
        };
        assert_eq!(end(15), ("Two.".into(), 15));
        assert_eq!(end(30), ("One. Two.".into(), 22));
    }

    #[test]
    fn a_failure_and_silence_tell_nothing() {
        let mut live = Live::default();
        let failed = live.look(&Grows(vec![0.1; SECOND]), |_| {
            Err(Failure::Other("x".into()))
        });
        assert_eq!(failed, None);
        assert_eq!(look(&mut live, &Grows(vec![0.; 4 * SECOND]), "x"), None);
    }
}
