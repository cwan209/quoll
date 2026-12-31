//! The app's notes on pictures of the chat: written there, sent from the message box.

use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Global};

use super::notes::Notes;

struct Kept(Entity<Notes>);

impl Global for Kept {}

/// The app's notes that wait to be sent, made on first use.
pub fn notes(cx: &mut App) -> Entity<Notes> {
    if let Some(kept) = cx.try_global::<Kept>() {
        return kept.0.clone();
    }
    let notes = cx.new(|_| Notes::default());
    cx.set_global(Kept(notes.clone()));
    notes
}
