//! An article's text. An agent wrote it: a link goes to one of its headings, a task, a web page or
//! a file and nothing else, and a picture is read from this Mac or is a link.

use std::path::PathBuf;

use gpui_kit::base::MarkdownExtensions;
use gpui_kit::base::text::{CaretAffinity, SelectionFormat, TextView};
use gpui_kit::component::text::TextViewState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, ScrollHandle, StyleRefinement, px, rems};

use crate::tf;
use crate::ui::diagram::with_diagrams;
use crate::ui::parts;
use crate::ui::{paths, pictures};
use crate::views::captain::links;
use crate::views::reader::doc::{Looked, on_this_mac};
use crate::views::reader::text::prepare;

/// Left over a heading a link went to.
const ABOVE: f32 = 16.;

#[derive(Debug)]
pub struct Text {
    state: Entity<TextViewState>,
    /// The folder of the file it is from: its links and pictures start there.
    base: Option<PathBuf>,
    looked: Looked,
    /// What the text is scrolled with. A click on a link takes only what may cross threads.
    scroll: Entity<ScrollHandle>,
}

impl Text {
    /// `text` as `reader::text::prepare` makes it.
    pub fn new(text: &str, base: Option<PathBuf>, scroll: &ScrollHandle, cx: &mut App) -> Self {
        let state = cx.new(|cx| TextViewState::markdown(text, cx).hit_testable(true));
        pictures::hold(&state, cx);
        Self {
            state,
            base,
            looked: Looked::default(),
            scroll: cx.new(|_| scroll.clone()),
        }
    }

    /// The folder of the text, when it is known only later.
    pub fn set_base(&mut self, base: Option<PathBuf>) {
        if self.base != base {
            self.base = base;
            self.looked = Looked::default();
        }
    }

    #[must_use]
    pub fn draw(&self, cx: &App) -> TextView {
        let style = crate::ui::markdown::style(cx).with_heading(|level| {
            let size = match level {
                1 => 1.25,
                2 => 1.125,
                _ => 1.,
            };
            StyleRefinement::default().text_size(rems(size))
        });
        let base = self.base.clone();
        let (state, scroll) = (self.state.clone(), self.scroll.clone());
        let source = on_this_mac(&self.looked, self.base.clone());
        TextView::new(&self.state)
            .style(style)
            // A list without its numbers, a link without its address: not what was copied.
            .selection_format(SelectionFormat::SourceAcrossStyles)
            .markdown_extensions(with_diagrams(MarkdownExtensions::default().frontmatter()))
            .image_source(pictures::own(self.state.entity_id(), source, cx))
            .on_link_click(move |url, ev, _, cx| {
                if ev.is_right_click() {
                    return;
                }
                match url.strip_prefix('#') {
                    Some(name) => go_to(name, state.clone(), scroll.clone(), cx),
                    None => links::follow(url, base.clone(), cx),
                }
            })
            // The words of a link are the agent's; this is where it goes.
            .link_tooltip(|url, window, cx| parts::whole(url.clone())(window, cx))
    }
}

/// Scrolls to the heading a `#name` link means.
fn go_to(name: &str, state: Entity<TextViewState>, scroll: Entity<ScrollHandle>, cx: &mut App) {
    links::forget_unopened(cx);
    let name = paths::percent_decode(name).unwrap_or_else(|| name.to_owned());
    let source = state.read(cx).rendered_text().source().to_owned();
    let headings = cx.background_spawn(async move { prepare(&source).headings });
    cx.spawn(async move |cx| {
        let headings = headings.await;
        cx.update(|cx| {
            let line = headings.get(&name.to_lowercase()).and_then(|at| {
                let text = state.read(cx);
                text.bounds_for_source_offset(*at, CaretAffinity::Downstream)
            });
            let Some(line) = line else {
                let why = tf!(
                    "这篇里没有「{name}」这一节",
                    "No section \"{name}\" in this text"
                );
                links::not_opened(why, cx);
                return;
            };
            let scroll = scroll.read(cx).clone();
            let mut to = scroll.offset();
            to.y -= line.top() - scroll.bounds().top() - px(ABOVE);
            scroll.set_offset(to);
            state.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}
