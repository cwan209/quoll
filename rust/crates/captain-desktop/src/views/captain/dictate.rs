//! Speaking instead of typing (Luke 12/30: "懒得打字"): hold ⌥ in the message box, or click the
//! microphone, and what was said lands at the cursor. It is never sent by itself: the person reads
//! it and presses Enter. Everything is recognised on this machine (`captain-voice`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use captain_voice::model::Source;
use captain_voice::worker::{Failure, Said, Voice};
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Entity, Focusable as _, Global, KeystrokeEvent, Modifiers, Subscription, Window,
};

use self::getting::Got;
use super::picker::Picker;
use crate::store::Store;
use crate::{t, tf};

mod getting;
mod line;
pub mod words;

/// ⌥ is held this long before it means speaking: ⌥← and ⌥⌫ are pressed faster.
const HOLD: Duration = Duration::from_millis(250);

/// What this machine hears with. Without it (another system, a build without the engine) the box
/// has no microphone.
#[derive(Clone)]
#[allow(missing_debug_implementations)] // holds a closure
pub struct Ears {
    pub model: Source,
    /// Where the model's file is.
    pub dir: PathBuf,
    pub open: Rc<dyn Fn(PathBuf) -> Voice>,
}

impl Global for Ears {}

/// Lets the box hear, if this build can.
#[cfg_attr(
    not(all(target_os = "macos", feature = "voice")),
    allow(unused_variables)
)]
pub fn install(captain_home: &Path, cx: &mut App) {
    #[cfg(all(target_os = "macos", feature = "voice"))]
    cx.set_global(Ears {
        model: captain_voice::model::MODEL,
        dir: captain_home.join("voice"),
        open: Rc::new(open),
    });
}

#[cfg(all(target_os = "macos", feature = "voice", not(feature = "driver")))]
use captain_voice::hear as open;

/// An app that a script drives takes the recordings in `CAPTAIN_VOICE_TAPES` (a list like `PATH`) for
/// the microphone: a check on someone's Mac must not listen to them.
#[cfg(all(target_os = "macos", feature = "voice", feature = "driver"))]
fn open(model: PathBuf) -> Voice {
    match std::env::var_os("CAPTAIN_VOICE_TAPES") {
        Some(tapes) => captain_voice::hear_tapes(std::env::split_paths(&tapes).collect(), model),
        None => captain_voice::hear(model),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Key,
    Button,
}

enum Step {
    Idle,
    /// ⌥ is down, for how long is to be seen.
    Held,
    /// The microphone was asked for; `true` once sound comes in.
    Hearing(By, bool),
    Writing(By),
    /// The model is not there: the person is asked whether to get it.
    Offer,
    Getting(u64, Arc<AtomicBool>),
}

#[allow(missing_debug_implementations)] // holds entities
pub struct Dictation {
    store: Entity<Store>,
    input: Entity<TextareaState>,
    picker: Entity<Picker>,
    ears: Option<Ears>,
    voice: Option<Voice>,
    step: Step,
    /// Counts the times ⌥ went down: the wait of an earlier one is not for this one.
    holds: u64,
    /// How the last try went, and whether it failed.
    note: Option<(String, bool)>,
    _subs: Vec<Subscription>,
}

impl Dictation {
    pub fn new(
        store: Entity<Store>,
        input: Entity<TextareaState>,
        picker: Entity<Picker>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ears = cx.try_global::<Ears>().cloned();
        let mut subs = Vec::new();
        if ears.is_some() {
            let me = cx.weak_entity();
            // Before the box sees the key: a shortcut with ⌥ never arrives there as a key.
            subs.push(cx.intercept_keystrokes(move |ev, _, cx| {
                let _ = me.update(cx, |this, cx| this.key(ev, cx));
            }));
            // Its drop waits until the model is out of the memory.
            subs.push(cx.on_app_quit(|this, _| {
                this.voice = None;
                async {}
            }));
            // Letting go of ⌥ is not told to a box or a window without the keyboard.
            let focus = input.read(cx).focus_handle(cx);
            subs.push(cx.on_blur(&focus, window, |this, _, cx| this.let_go(By::Key, cx)));
            subs.push(cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.let_go(By::Key, cx);
                    this.let_go(By::Button, cx);
                }
            }));
        }
        Self {
            store,
            input,
            picker,
            ears,
            voice: None,
            step: Step::Idle,
            holds: 0,
            note: None,
            _subs: subs,
        }
    }

    fn model(&self) -> Option<PathBuf> {
        self.ears.as_ref().and_then(|e| e.model.ready(&e.dir))
    }

    /// The keys held with others or alone, while the box has the keyboard.
    pub(super) fn modifiers(
        &mut self,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alone = held == Modifiers::alt();
        match self.step {
            Step::Idle if alone => {
                let input = self.input.read(cx);
                if !input.focus_handle(cx).is_focused(window)
                    || input.is_composing()
                    // Only the button offers the download: ⌥ is pressed for other things too.
                    || self.model().is_none()
                {
                    return;
                }
                self.step = Step::Held;
                self.holds += 1;
                let nth = self.holds;
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(HOLD).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if matches!(this.step, Step::Held) && this.holds == nth {
                            this.start(By::Key, window, cx);
                        }
                    });
                })
                .detach();
            }
            Step::Held if !alone => self.step = Step::Idle,
            Step::Hearing(By::Key, _) if !held.alt => self.let_go(By::Key, cx),
            Step::Hearing(By::Key, _) if !alone => self.cancel(cx),
            _ => {}
        }
    }

    /// Any key pressed: ⌥ was held for that one. While the button's recording runs, Esc drops it.
    fn key(&mut self, ev: &KeystrokeEvent, cx: &mut Context<Self>) {
        // GPUI tells of ⌥ let go of alone as a key of that name; `modifiers` hears it too.
        if ev.keystroke.key == "alt" {
            return;
        }
        match self.step {
            Step::Held => self.step = Step::Idle,
            Step::Hearing(By::Key, _) => self.cancel(cx),
            Step::Hearing(By::Button, _) if ev.keystroke.key == "escape" => {
                self.cancel(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(super) fn click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step {
            Step::Idle | Step::Held if self.model().is_some() => self.start(By::Button, window, cx),
            Step::Idle | Step::Held => {
                self.note = None;
                self.step = Step::Offer;
            }
            Step::Hearing(by, _) => self.let_go(by, cx),
            Step::Offer => self.step = Step::Idle,
            Step::Writing(_) | Step::Getting(..) => {}
        }
        cx.notify();
    }

    fn start(&mut self, by: By, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(ears), Some(model)) = (self.ears.clone(), self.model()) else {
            return;
        };
        self.note = None;
        self.step = Step::Hearing(by, false);
        self.picker.update(cx, Picker::read_prs);
        if self.voice.is_none() {
            let mut voice = (ears.open)(model);
            Self::listen(&mut voice, window, cx);
            self.voice = Some(voice);
        }
        if let Some(v) = &self.voice {
            v.start(words::names(self.store.read(cx).data()));
        }
        cx.notify();
    }

    /// Hands what the voice's thread says to this one.
    fn listen(voice: &mut Voice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(said) = voice.said() else {
            return;
        };
        let (tell, news) = async_channel::unbounded();
        std::thread::spawn(move || {
            for s in said {
                if tell.try_send(s).is_err() {
                    return;
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(said) = news.recv().await {
                let heard = this.update_in(cx, |this, window, cx| this.heard(said, window, cx));
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The recording is over: write it down.
    fn let_go(&mut self, was: By, cx: &mut Context<Self>) {
        match self.step {
            Step::Held => self.step = Step::Idle,
            Step::Hearing(by, _) if by == was => {
                self.step = Step::Writing(by);
                if let Some(v) = &self.voice {
                    v.stop();
                }
                cx.notify();
            }
            _ => {}
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &self.voice {
            v.cancel();
        }
        self.step = Step::Idle;
        cx.notify();
    }

    fn heard(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        match said {
            Said::Listening => {
                if let Step::Hearing(_, on) = &mut self.step {
                    *on = true;
                }
            }
            Said::Full => {
                if let Step::Hearing(by, _) = self.step {
                    self.let_go(by, cx);
                }
            }
            Said::Preparing | Said::Ready | Said::SoFar(_) => {}
            Said::Text(text) => {
                let by = match self.step {
                    Step::Writing(by) => by,
                    _ => By::Key,
                };
                self.step = Step::Idle;
                self.write(&text, by, window, cx);
            }
            Said::Failed(why) => {
                self.step = Step::Idle;
                self.note = Some((failure(&why), true));
            }
        }
        cx.notify();
    }

    /// Puts the words at the cursor, in place of what is selected.
    fn write(&mut self, text: &str, by: By, window: &mut Window, cx: &mut Context<Self>) {
        if text.is_empty() {
            let none = t!("没听到说话", "Heard nothing");
            self.note = Some((none.to_owned(), false));
            return;
        }
        self.input.update(cx, |s, cx| {
            let (value, at) = (s.value(), s.selected_range());
            let before = value.get(..at.start).unwrap_or_default();
            let after = value.get(at.end..).unwrap_or_default();
            s.replace(words::between(before, text, after), window, cx);
            if by == By::Button {
                s.focus(window, cx);
            }
        });
        let strange = words::strange_prs(text, &self.picker.read(cx).pr_numbers());
        if !strange.is_empty() {
            let numbers: Vec<String> = strange.iter().map(|n| format!("PR {n}")).collect();
            self.note = Some((
                tf!(
                    "Quoll 不知道 {}，看看号码听对没有",
                    "Quoll does not know {}: check the number",
                    numbers.join(t!("、", ", "))
                ),
                true,
            ));
        }
    }

    /// The person said yes to the download.
    fn get(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ears) = self.ears.clone() else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.note = None;
        self.step = Step::Getting(0, Arc::clone(&stop));
        cx.notify();
        let news = getting::get(ears.model, &ears.dir, stop);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(got) = news.recv().await {
                let told = this.update_in(cx, |this, _, cx| {
                    match got {
                        Got::Bytes(have) => {
                            if let Step::Getting(n, _) = &mut this.step {
                                *n = have;
                            }
                        }
                        Got::End(end) => {
                            this.step = Step::Idle;
                            this.note = match end {
                                Ok(()) => Some((
                                    t!(
                                        "可以说话了：在输入框里按住 ⌥ 说，松开就写下来",
                                        "Ready: hold ⌥ in the box and speak, let go to have it written"
                                    )
                                    .to_owned(),
                                    false,
                                )),
                                Err(e) => getting::failed(&e, ears.model, &ears.dir)
                                    .map(|why| (why, true)),
                            };
                        }
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn stop_getting(&self) {
        if let Step::Getting(_, stop) = &self.step {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn failure(why: &Failure) -> String {
    match why {
        Failure::NotAllowed => t!(
            "macOS 没让 Quoll 用麦克风。到「系统设置 → 隐私与安全性 → 麦克风」打开 Quoll，再说一次",
            "macOS keeps the microphone from Quoll. Allow it in System Settings → Privacy & Security → Microphone, then speak again"
        )
        .to_owned(),
        Failure::NoMicrophone => {
            t!("没找到麦克风", "No microphone found").to_owned()
        }
        Failure::Other(e) => tf!("没写下来：{}", "Could not write it down: {}", e),
    }
}
