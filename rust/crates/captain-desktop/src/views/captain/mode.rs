//! Chat or terminal in the Captain panel, and ⌘J asking for the switch from anywhere. The key is
//! app-level (`app::shell`) and has no window, so it leaves a [`Wanted`] that the panel takes:
//! at once when Home is showing, or as Home is built when it was not. The new-task page leaves its
//! message for Captain the same way.

use gpui_kit::{App, BorrowAppContext as _, Global};

use crate::app::nav;
use crate::app::routes::Route;
use crate::t;
use crate::ui::glyph::Glyph;

/// What the panel was asked for from outside it, until it takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switch {
    /// Pressed on Home: the other view.
    Toggle,
    /// Pressed on another page, where the panel is out of sight: the terminal, whatever it showed.
    Terminal,
    /// A new task's words: shows the chat and sends them there as the person's message.
    Say(String),
    /// The chat with these words begun in its box, for the person to finish.
    Write(String),
    /// The chat with the box to find words in it, these if any.
    Find(Option<String>),
}

#[derive(Debug, Default)]
pub struct Wanted(Option<Switch>);

impl Global for Wanted {}

/// ⌘J: goes Home if need be, and asks the panel there to switch.
pub fn ask(cx: &mut App) {
    let home = *nav::navigator(cx).read(cx).current() == Route::Home;
    // Home first: coming back to it focuses the cards, and the switch must focus after that.
    nav::go(Route::Home, cx);
    cx.update_default_global(|w: &mut Wanted, _| {
        w.0 = Some(if home {
            Switch::Toggle
        } else {
            Switch::Terminal
        });
    });
}

/// Goes Home and has the panel send `text` to Captain.
pub fn say(text: String, cx: &mut App) {
    nav::go(Route::Home, cx);
    cx.set_global(Wanted(Some(Switch::Say(text))));
}

/// Goes Home and begins a message to Captain with `text`.
pub fn write(text: String, cx: &mut App) {
    nav::go(Route::Home, cx);
    cx.set_global(Wanted(Some(Switch::Write(text))));
}

/// ⌘F. Only on Home: the library and the terminals take the same key for their own search.
pub fn find(cx: &mut App) {
    if *nav::navigator(cx).read(cx).current() != Route::Home {
        return cx.propagate();
    }
    nav::unless_asking(cx, |cx| cx.set_global(Wanted(Some(Switch::Find(None)))));
}

/// Goes Home and looks for `words` in the chat there.
pub fn find_words(words: String, cx: &mut App) {
    nav::go(Route::Home, cx);
    cx.set_global(Wanted(Some(Switch::Find(Some(words)))));
}

/// Taken once. Reads before it writes: writing notifies the panel that calls this.
pub fn take(cx: &mut App) -> Option<Switch> {
    let wanted = cx.try_global::<Wanted>()?.0.clone()?;
    cx.set_global(Wanted(None));
    Some(wanted)
}

/// The button switches to the other view, so it names that one.
#[must_use]
pub fn label(terminal: bool) -> &'static str {
    if terminal {
        t!("对话", "Chat")
    } else {
        // Not just 终端: the person's own terminal is on the same page.
        t!("Quoll 终端", "Quoll's terminal")
    }
}

#[must_use]
pub fn glyph(terminal: bool) -> Glyph {
    if terminal {
        Glyph::Chat
    } else {
        Glyph::Terminal
    }
}

/// The button's tooltip.
#[must_use]
pub fn tip(terminal: bool) -> &'static str {
    if terminal {
        t!("切换到对话", "Switch to the chat")
    } else {
        t!("切换到 Quoll 终端", "Switch to Quoll's terminal")
    }
}
