//! The one thread that listens and recognises, so the window never waits for either.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::live::Live;
use crate::sound::{self, Worth};
use crate::spoken;

/// The model leaves the memory when nothing was said for this long; it is back in 0.2 s.
const KEEP: Duration = Duration::from_mins(10);
/// A key that got stuck must not record for hours.
const LONGEST: Duration = Duration::from_mins(3);
/// How often the thread looks at a running recording.
const LOOK: Duration = Duration::from_millis(30);
/// How long the end of a [`Voice`] waits for its thread. A sentence takes under a second.
const LAST: Duration = Duration::from_secs(5);

/// Why nothing was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// macOS keeps the microphone from this app.
    NotAllowed,
    NoMicrophone,
    Other(String),
}

/// What the thread has to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The microphone is on: speak now.
    Listening,
    /// The recording ended by itself, at its longest.
    Full,
    /// The model is not in the memory yet: words come late.
    Preparing,
    Ready,
    /// What was said until now, while the recording goes on; each one replaces the last.
    SoFar(String),
    /// The recording as text; empty when there was no speech in it.
    Text(String),
    Failed(Failure),
}

/// An open microphone.
pub trait Recording {
    /// Sound has begun to come in. Only zeros, as from a microphone that is kept shut, are none.
    fn started(&self) -> bool;
    /// What it heard from this sample on until now, at [`sound::RATE`].
    fn since(&self, from: usize) -> Vec<f32>;
    /// Shuts the microphone: all it heard, at [`sound::RATE`].
    fn finish(self: Box<Self>) -> Vec<f32>;
}

pub trait Recogniser {
    fn text(&mut self, sound: &[f32], names: &[String]) -> Result<String, Failure>;
}

pub type Open = Box<dyn FnMut() -> Result<Box<dyn Recording>, Failure> + Send>;
pub type Load = Box<dyn FnMut() -> Result<Box<dyn Recogniser>, Failure> + Send>;

enum Do {
    Start(Vec<String>),
    Stop,
    Cancel,
}

/// The thread's handle. Dropped, it ends any recording and waits until the model is out of the memory:
/// a program that exits with it still there is ended by the engine's own clean-up as a crash (Mac
/// mini, 12/30). So the app drops this before it quits.
#[derive(Debug)]
pub struct Voice {
    /// None only while this is dropped.
    todo: Option<Sender<Do>>,
    /// Its other end goes when the thread is through.
    through: Receiver<()>,
    said: Option<Receiver<Said>>,
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.todo = None;
        let _ = self.through.recv_timeout(LAST);
    }
}

impl Voice {
    #[must_use]
    pub fn new(open: Open, load: Load) -> Self {
        let (todo, asked) = channel();
        let (tell, said) = channel();
        let (end, through) = channel::<()>();
        std::thread::spawn(move || {
            Thread {
                open,
                load,
                model: None,
                tell,
            }
            .run(&asked);
            drop(end);
        });
        Self {
            todo: Some(todo),
            through,
            said: Some(said),
        }
    }

    /// Where the thread's words arrive; there is one of these.
    pub fn said(&mut self) -> Option<Receiver<Said>> {
        self.said.take()
    }

    /// Opens the microphone. `names` may be said.
    pub fn start(&self, names: Vec<String>) {
        self.ask(Do::Start(names));
    }

    /// Ends the recording and has all of it written down.
    pub fn stop(&self) {
        self.ask(Do::Stop);
    }

    /// Ends the recording and forgets it.
    pub fn cancel(&self) {
        self.ask(Do::Cancel);
    }

    fn ask(&self, what: Do) {
        if let Some(todo) = &self.todo {
            let _ = todo.send(what);
        }
    }
}

struct Thread {
    open: Open,
    load: Load,
    model: Option<Box<dyn Recogniser>>,
    tell: Sender<Said>,
}

/// How a recording came to its end.
enum End {
    Stop(Live),
    Cancel,
    Gone,
}

impl Thread {
    fn run(mut self, asked: &Receiver<Do>) {
        loop {
            match asked.recv_timeout(KEEP) {
                Ok(Do::Start(names)) => {
                    if !self.record(asked, &names) {
                        return;
                    }
                }
                // Of a recording that failed to begin.
                Ok(Do::Stop | Do::Cancel) => {}
                Err(RecvTimeoutError::Timeout) => self.model = None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// One recording, from the key down to its text. False when nobody listens any more.
    fn record(&mut self, asked: &Receiver<Do>, names: &[String]) -> bool {
        let recording = match (self.open)() {
            Ok(r) => r,
            Err(e) => return self.say(Said::Failed(e)),
        };
        let live = match self.wait(recording.as_ref(), asked, names) {
            End::Stop(live) => live,
            End::Cancel => return true,
            End::Gone => return false,
        };
        let sound = recording.finish();
        let said = match sound::worth(&sound) {
            Worth::TooShort => Said::Text(String::new()),
            Worth::Muted => Said::Failed(Failure::NotAllowed),
            Worth::Speech => match live.end(&sound, |s| self.recognise(s, names)) {
                Ok(text) => Said::Text(text),
                Err(e) => Said::Failed(e),
            },
        };
        self.say(said)
    }

    fn wait(&mut self, recording: &dyn Recording, asked: &Receiver<Do>, names: &[String]) -> End {
        let since = Instant::now();
        let mut live = Live::default();
        let (mut listening, mut full) = (false, false);
        loop {
            if !listening && recording.started() {
                listening = true;
                self.say(Said::Listening);
                // While the person speaks, so that they do not wait for it afterwards. If it fails,
                // it fails again when there is something to write down.
                if self.model.is_none() {
                    self.say(Said::Preparing);
                    let _ = self.loaded();
                    self.say(Said::Ready);
                }
            }
            if !full && since.elapsed() > LONGEST {
                full = true;
                self.say(Said::Full);
            }
            match asked.recv_timeout(LOOK) {
                Ok(Do::Stop) => return End::Stop(live),
                Ok(Do::Cancel) => return End::Cancel,
                Ok(Do::Start(_)) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return End::Gone,
            }
            if listening
                && !full
                && let Some(text) = live.look(recording, |s| self.recognise(s, names))
            {
                self.say(Said::SoFar(text));
            }
        }
    }

    fn loaded(&mut self) -> Result<&mut Box<dyn Recogniser>, Failure> {
        let model = match self.model.take() {
            Some(m) => m,
            None => (self.load)()?,
        };
        Ok(self.model.insert(model))
    }

    fn recognise(&mut self, sound: &[f32], names: &[String]) -> Result<String, Failure> {
        let text = self.loaded()?.text(sound, names)?;
        Ok(spoken::tidy(&text, names))
    }

    fn say(&self, said: Said) -> bool {
        self.tell.send(said).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Tape(Vec<f32>);

    impl Recording for Tape {
        fn started(&self) -> bool {
            true
        }
        fn since(&self, _: usize) -> Vec<f32> {
            Vec::new()
        }
        fn finish(self: Box<Self>) -> Vec<f32> {
            self.0
        }
    }

    struct Writes(&'static str);

    impl Recogniser for Writes {
        fn text(&mut self, _: &[f32], _: &[String]) -> Result<String, Failure> {
            Ok(self.0.into())
        }
    }

    fn voice(level: f32, text: &'static str) -> (Voice, Receiver<Said>, Arc<AtomicUsize>) {
        let loads = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&loads);
        let mut v = Voice::new(
            Box::new(move || Ok(Box::new(Tape(vec![level; 16_000])))),
            Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Writes(text)))
            }),
        );
        let said = v.said().unwrap();
        (v, said, loads)
    }

    fn next(said: &Receiver<Said>) -> Said {
        loop {
            match said.recv_timeout(Duration::from_secs(5)).unwrap() {
                Said::Preparing | Said::Ready => {}
                other => return other,
            }
        }
    }

    #[test]
    fn speech_becomes_tidy_text_and_the_model_is_loaded_once() {
        let (v, said, loads) = voice(0.1, "先别合并PR二七三一");
        for _ in 0..2 {
            v.start(Vec::new());
            assert_eq!(next(&said), Said::Listening);
            v.stop();
            assert_eq!(next(&said), Said::Text("先别合并PR 2731".into()));
        }
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_words_come_while_they_are_said() {
        struct Runs(Vec<f32>);
        impl Recording for Runs {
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
        let mut v = Voice::new(
            Box::new(|| Ok(Box::new(Runs(vec![0.1; 16_000])))),
            Box::new(|| Ok(Box::new(Writes("看PR二七三一的。")))),
        );
        let said = v.said().unwrap();
        v.start(Vec::new());
        assert_eq!(next(&said), Said::Listening);
        assert_eq!(next(&said), Said::SoFar("看PR 2731的".into()));
        v.stop();
        assert_eq!(next(&said), Said::Text("看PR 2731的。".into()));
    }

    #[test]
    fn once_the_voice_is_gone_the_model_is_too() {
        struct Held(Arc<AtomicUsize>);
        impl Recogniser for Held {
            fn text(&mut self, _: &[f32], _: &[String]) -> Result<String, Failure> {
                Ok("x".into())
            }
        }
        impl Drop for Held {
            fn drop(&mut self) {
                std::thread::sleep(Duration::from_millis(100));
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let gone = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&gone);
        let mut v = Voice::new(
            Box::new(|| Ok(Box::new(Tape(vec![0.1; 16_000])))),
            Box::new(move || Ok(Box::new(Held(Arc::clone(&count))))),
        );
        let said = v.said().unwrap();
        v.start(Vec::new());
        v.stop();
        assert_eq!(next(&said), Said::Listening);
        assert_eq!(next(&said), Said::Text("x".into()));
        drop(v);
        assert_eq!(gone.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_cancelled_recording_says_nothing() {
        let (v, said, _) = voice(0.1, "x");
        v.start(Vec::new());
        assert_eq!(next(&said), Said::Listening);
        v.cancel();
        v.start(Vec::new());
        assert_eq!(
            next(&said),
            Said::Listening,
            "the next one, no text between"
        );
    }

    #[test]
    fn a_microphone_that_macos_keeps_shut_is_named() {
        let (v, said, _) = voice(0., "x");
        v.start(Vec::new());
        v.stop();
        assert_eq!(next(&said), Said::Listening);
        assert_eq!(next(&said), Said::Failed(Failure::NotAllowed));
    }

    #[test]
    fn a_microphone_that_does_not_open_leaves_the_thread_alive() {
        let mut tries = 0;
        let mut v = Voice::new(
            Box::new(move || {
                tries += 1;
                if tries == 1 {
                    return Err(Failure::NoMicrophone);
                }
                Ok(Box::new(Tape(vec![0.1; 16_000])))
            }),
            Box::new(|| Ok(Box::new(Writes("好")))),
        );
        let said = v.said().unwrap();
        v.start(Vec::new());
        v.stop();
        assert_eq!(next(&said), Said::Failed(Failure::NoMicrophone));
        v.start(Vec::new());
        v.stop();
        assert_eq!(next(&said), Said::Listening);
        assert_eq!(next(&said), Said::Text("好".into()));
    }
}
