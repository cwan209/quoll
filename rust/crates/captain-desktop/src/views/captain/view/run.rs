//! ▶ on a command in the conversation: it runs at its block, and Quoll answers what came of it.

use std::time::Instant;

use gpui_kit::component::text::TextViewState;
use gpui_kit::{Context, Entity, Window};

use super::super::ran::{self, Changed, Key, Runs};
use super::super::run_block::Command;
use super::CaptainPanel;
use crate::term::pane::TermPane;

impl CaptainPanel {
    /// Runs a block's command in Captain's workspace, with the keyboard in its pane: it may ask for
    /// something, even a password, and typing that into the chat box sent it to Captain (C21, 12/22).
    pub(super) fn start_run(
        &mut self,
        key: Key,
        cmd: &Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = self.store.read(cx).data();
        let dir = d
            .runs
            .values()
            .find(|r| r.role == "captain" && r.ended_at.is_none() && !r.cwd.is_empty())
            .map(|r| r.cwd.clone())
            .or_else(|| std::env::var("HOME").ok())
            .unwrap_or_default();
        let pane = ran::runs(cx).update(cx, |r, cx| r.start(key, cmd, &dir, cx));
        if let Some(pane) = pane {
            let focus = pane.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
    }

    pub(super) fn ran_changed(
        &mut self,
        runs: &Entity<Runs>,
        ev: &Changed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Changed::Looks(key) | Changed::Ended(key)) = ev;
        if matches!(ev, Changed::Ended(_)) {
            // The box has the keys again, unless the person may still be typing for the command: in
            // the middle of a line, or a password again after a wrong one. That must not land in
            // the chat.
            let pane = runs.read(cx).get(key).and_then(|r| r.pane.clone());
            let back = pane.is_none_or(|p| {
                let p = p.read(cx);
                let sh = p.shared.borrow();
                let answered = sh.last_typed == Some(b'\r') && p.exit_code() == Some(0);
                (!sh.typed || answered) && p.focus_handle().is_focused(window)
            });
            if back {
                self.focus(window, cx);
            }
            // Quoll goes on with it now, as with a message.
            self.sent_at = Some(Instant::now());
            self.desk.sent();
            Self::thinks_no_longer_than_it_may(cx);
        }
        // A message keeps the height its blocks had at first.
        for (line, md) in &self.chat {
            if line.turn == key.0 {
                md.update(cx, TextViewState::invalidate_inline_layout);
            }
        }
        cx.notify();
    }

    /// The pane of the command of this message: a fake store runs nothing, so its owner feeds it.
    #[must_use]
    pub fn run_pane(turn: &str, command: &str, cx: &mut gpui_kit::App) -> Option<Entity<TermPane>> {
        let key = (turn.to_owned(), command.to_owned());
        ran::runs(cx).read(cx).get(&key)?.pane.clone()
    }
}
