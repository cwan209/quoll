//! Folding away what a file's changes leave alone. The diff draws the folds and their arrows; here
//! is the button for the whole file, and what must not stay folded. Part of [`super::CodeView`].

use std::sync::Arc;

use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::diff::{DiffLinePosition, DiffSide, DiffState};
use gpui_kit::prelude::*;
use serde_json::Value;

use super::super::fold::{first_shown, folded, folds};
use super::super::model::{diff_call, patch_call};
use super::super::notes::{diff_side, side as side_of};
use super::super::notes_view::NEW;
use super::super::review::Side;
use super::{CodeView, Shown};
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;

#[derive(Default)]
pub(super) struct Folds {
    /// The person unfolded all of the open file.
    pub open: bool,
    /// The commented lines already seen to, in which text.
    seen: (Option<Arc<str>>, Vec<(Side, u32)>),
}

/// To the line that was on top before the folds changed. A file nobody had scrolled yet starts at
/// its header: its first line would be under that. `start`: the line on top then.
fn back_to(
    s: &mut DiffState,
    top: Option<DiffLinePosition>,
    path: &str,
    start: usize,
    cx: &mut Context<DiffState>,
) {
    match top {
        Some(top) if top.line() > start => s.scroll_to_line(top, cx),
        _ => s.scroll_to_file(path, cx),
    }
}

impl CodeView {
    /// A file's patch in full. A daemon from before protocol 1.113 refuses the word: it is asked
    /// for its usual patch.
    pub(super) fn ask_patch(
        task: &str,
        path: &str,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<Value, CaptainError>, &mut Context<Self>) + 'static,
    ) {
        let usual = diff_call(task, Some(path));
        Self::send(&patch_call(task, path), cx, move |this, reply, cx| {
            if matches!(&reply, Err(e) if e.code() == ErrorCode::Validation) {
                Self::send(&usual, cx, done);
            } else {
                done(this, reply, cx);
            }
        });
    }

    /// Unfolds the lines that have a comment, once each: the person may fold them again.
    pub(super) fn show_commented(&mut self, cx: &mut Context<Self>) {
        let Shown::Patch {
            path, text, state, ..
        } = &self.shown
        else {
            return;
        };
        let again = self
            .folds
            .seen
            .0
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, text));
        if !again {
            self.folds.seen = (Some(text.clone()), Vec::new());
        }
        let seen = &mut self.folds.seen.1;
        let mut fresh = Vec::new();
        for m in &self.marks.2 {
            let Some(at) = m.position() else { continue };
            let Ok(line) = u32::try_from(at.line()) else {
                continue;
            };
            let at = (side_of(at.side()), line);
            if seen.contains(&at) {
                continue;
            }
            seen.push(at);
            // The person is writing there, so the line is on screen; unless the text just changed
            // under the box, which folded everything again.
            if !again || m.id().to_string() != NEW {
                fresh.push(at);
            }
        }
        let hidden = folded(text, &fresh);
        if hidden.is_empty() || self.folds.open {
            return;
        }
        let (path, start) = (path.clone(), first_shown(text) as usize);
        state.update(cx, |s, cx| {
            // Going to a line is the only way to unfold just that part, so go back after it.
            let top = s.top_visible_line(DiffSide::Modified);
            for (side, line) in hidden {
                let at = DiffLinePosition::new(path.clone(), diff_side(side), line as usize);
                s.scroll_to_line(at, cx);
            }
            back_to(s, top, &path, start, cx);
        });
    }

    /// All of the open file, or only what is around its changes.
    pub(super) fn fold_switch(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let Shown::Patch { text, .. } = &self.shown else {
            return None;
        };
        if self.as_page() || self.inner().is_some() || !folds(text) {
            return None;
        }
        let open = self.folds.open;
        let (glyph, name) = if open {
            (
                Glyph::CloseAll,
                t!("折起没改的行", "Fold the unchanged lines"),
            )
        } else {
            (Glyph::OpenAll, t!("展开整个文件", "Show the whole file"))
        };
        Some(
            parts::icon("code-unfold", glyph, name, cx)
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.unfold(!this.folds.open, cx))),
        )
    }

    fn unfold(&mut self, open: bool, cx: &mut Context<Self>) {
        self.folds.open = open;
        if let Shown::Patch {
            state, path, text, ..
        } = &self.shown
        {
            state.update(cx, |s, cx| {
                let top = s.top_visible_line(DiffSide::Modified);
                if open {
                    s.expand_unchanged(cx);
                } else {
                    s.collapse_unchanged(cx);
                }
                back_to(s, top, path, first_shown(text) as usize, cx);
            });
        }
        if !open {
            self.folds.seen = (None, Vec::new());
            self.show_commented(cx);
        }
        cx.notify();
    }
}
