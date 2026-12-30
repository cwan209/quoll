//! The line of words under a name in the list of tasks: how it stands, or the subtask that is being
//! worked on (Luke, 12/30: "Working" alone did not say which).

use gpui_kit::App;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;

use super::super::rollup::Rollup;
use super::tasks::{GAP, MAIN_MARK, MARK, UNDER, small};
use super::{Sidebar, sized};
use crate::store::model::{Data, Delivery, Node};
use crate::t;
use crate::ui::tone::Tone;
use crate::views::standing::{held_by, in_line, standing, tone};
use crate::views::status::{Status, done_of};

pub(super) struct Under {
    text: String,
    /// What stays when the text has to be cut: how many more are worked on, and how far it is.
    tail: Option<String>,
}

impl From<String> for Under {
    fn from(text: String) -> Self {
        Self { text, tail: None }
    }
}

impl Under {
    pub(super) fn whole(&self) -> String {
        format!("{}{}", self.text, self.tail.as_deref().unwrap_or_default())
    }

    /// `Write the tests · 1/3`, and `Write the tests +1 · 1/3` with another one beside it. That it
    /// is being worked on is what its colour and the moving mark say.
    fn at_work(at: &Node, others: usize, count: Option<(u32, u32)>) -> Self {
        let others = (others > 0).then(|| format!(" +{others}"));
        let count = count.map(|(done, of)| format!(" · {done}/{of}"));
        let tail = others.unwrap_or_default() + &count.unwrap_or_default();
        Self {
            text: at.title.clone(),
            tail: (!tail.is_empty()).then_some(tail),
        }
    }

    pub(super) fn draw(&self, id: &str, status: Status, main: bool, cx: &App) -> gpui_kit::Div {
        // 刚完成: the tick has the colour, the word stays quiet.
        let tone = if status == Status::Done {
            Tone::Muted
        } else {
            tone(status, Delivery::Over)
        };
        let line = |name: String, text: &str| {
            small(name, text.to_owned().into(), tone, cx)
                .h(sized(UNDER))
                .line_height(sized(UNDER))
        };
        let words = line(format!("task-standing-{id}"), &self.text)
            .min_w_0()
            .flex_shrink_1()
            .truncate();
        let tail = (self.tail.as_ref()).map(|t| line(format!("task-count-{id}"), t));
        let said = h_flex()
            .flex_1()
            .min_w_0()
            .pl(sized(if main { MAIN_MARK } else { MARK } + GAP))
            .child(words)
            .children(tail);
        h_flex().w_full().h(sized(UNDER)).child(said)
    }
}

impl Sidebar {
    /// The words under a main task's title; none under a finished one that has been seen. A subtask
    /// has its word at the right, too narrow for the name of what it waits for.
    pub(super) fn under(&self, d: &Data, n: &Node, depth: usize, below: &Rollup) -> Option<Under> {
        let words = self.kept_under(d, n, depth, below);
        let place = self.places.get(&n.id);
        // Two of the same name: only the repository tells which is which.
        let words = match place.filter(|_| self.namesakes.contains(&n.id)) {
            Some(place) => Some(match words {
                Some(w) => Under {
                    text: format!("{place} · {}", w.text),
                    tail: w.tail,
                },
                None => place.clone().into(),
            }),
            None => words,
        }?;
        // Only where a line stood already: one more would move every row below it.
        Some(if d.is_archiving(&n.id) {
            Status::Archiving.label().to_owned().into()
        } else {
            words
        })
    }

    fn kept_under(&self, d: &Data, n: &Node, depth: usize, below: &Rollup) -> Option<Under> {
        let status = below.kept(d, n);
        if depth > 0 {
            let held = (status == Status::Blocked).then(|| held_by(d, n)).flatten();
            return held.or_else(|| in_line(d, n, status)).map(Under::from);
        }
        if self.unseen.is_new(&n.id) {
            return Some(t!("刚完成", "Just done").to_owned().into());
        }
        let count = done_of(d, n);
        if let Some((at, others)) = below.at(n).filter(|_| status == Status::Running) {
            return Some(Under::at_work(at, others, count));
        }
        standing(d, n, status, below.doing(n, status), count).map(Under::from)
    }
}
