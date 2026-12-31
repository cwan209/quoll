//! The list of [`super::related`], to be placed on any page: a click opens the page in the browser,
//! the plus takes one more address.

use captain_client::CallOptions;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, Focusable as _, SharedString, Subscription, Task, TestSupportExt as _, Window,
    div, px,
};

use super::related::{self, Row};
use crate::store::Store;
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::ui::typing::sends;
use crate::views::failed;

pub struct RelatedLinks {
    store: Entity<Store>,
    root: String,
    rows: Vec<Row>,
    /// What the rows were read at.
    read_at: Option<(u64, Vec<(String, u64)>)>,
    reading: Task<()>,
    /// The box for one more, while it is open.
    adding: Option<(Entity<InputState>, Subscription)>,
    saving: Option<Task<()>>,
    /// Why the last one was not added.
    refused: Option<String>,
    _store: Subscription,
}

impl std::fmt::Debug for RelatedLinks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelatedLinks")
            .field("root", &self.root)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

impl RelatedLinks {
    /// The pages of the main task `root` and all under it.
    pub fn new(store: Entity<Store>, root: String, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&store, |this, _, cx| this.read(cx));
        let mut this = Self {
            store,
            root,
            rows: Vec::new(),
            read_at: None,
            reading: Task::ready(()),
            adding: None,
            saving: None,
            refused: None,
            _store: watch,
        };
        this.read(cx);
        this
    }

    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Reads the texts again when one may have changed, or the daemon was away.
    fn read(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let data = store.data();
        let at = Some((data.connects, related::stamp(data, &self.root)));
        if self.read_at == at {
            return;
        }
        self.read_at = at;
        let (method, params) = related::call(&self.root);
        let answer = store.call(method, &params, &CallOptions::default(), cx);
        self.reading = cx.spawn(async move |this, cx| {
            // Without an answer the old list stays: the next connection reads it again.
            let Ok(answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let rows = related::rows(&this.root, &related::tasks(&answer));
                if this.rows != rows {
                    this.rows = rows;
                    cx.notify();
                }
            });
        });
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refused = None;
        self.adding = if self.adding.is_some() {
            None
        } else {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(t!("贴一个链接，回车", "Paste a link, then Enter"))
            });
            window.focus(&input.focus_handle(cx), cx);
            let typed = cx.subscribe_in(
                &input,
                window,
                |this, input, ev: &InputEvent, window, cx| {
                    if sends(ev, input, window, cx) {
                        this.save(cx);
                    }
                },
            );
            Some((input, typed))
        };
        cx.notify();
    }

    /// Adds what is in the box to the task as it is now: agents write it too.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some((input, _)) = &self.adding else {
            return;
        };
        let typed = input.read(cx).value().to_string();
        if self.saving.is_some() || typed.trim().is_empty() {
            return;
        }
        self.refused = None;
        let task = self.store.read(cx).read_task(&self.root, cx);
        let store = self.store.clone();
        self.saving = Some(cx.spawn(async move |this, cx| {
            let sent = match task.await {
                Ok(n) => match related::add(&n, &typed) {
                    Some((method, params)) => {
                        let call = store.read_with(cx, |s, cx| {
                            s.call(method, &params, &CallOptions::default(), cx)
                        });
                        call.await.map(|_| true)
                    }
                    None => Ok(false),
                },
                Err(e) => Err(e),
            };
            let _ = this.update(cx, |this, cx| {
                this.saving = None;
                match sent {
                    Ok(true) => this.adding = None,
                    Ok(false) => {
                        let why = t!(
                            "这不是网页地址。PR 不用加，会自己列出来",
                            "Not a web address. Pull requests are listed by themselves"
                        );
                        this.refused = Some(why.to_owned());
                    }
                    Err(e) => this.refused = Some(failed(t!("加链接", "Add the link"), &e)),
                }
                cx.notify();
            });
        }));
    }

    fn row(i: usize, row: &Row, cx: &Context<Self>) -> impl IntoElement + use<> {
        let url = row.url.clone();
        let words = v_flex()
            .min_w_0()
            .flex_1()
            .child(div().text_sm().truncate().child(row.title.clone()))
            .child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(row.note.clone()),
            );
        h_flex()
            .id(SharedString::from(format!("related-{i}")))
            .test_support()
            .aria_label(SharedString::from(format!("{}, {}", row.title, row.note)))
            .gap_2p5()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .hover(|s| s.bg(Tone::Text.hsla(cx).opacity(0.08)))
            .on_click(move |_, _, cx| cx.open_url(&url))
            .child(
                glyph(&row.site)
                    .icon()
                    .size(px(15.))
                    .flex_none()
                    .text_color(Tone::Muted.hsla(cx)),
            )
            .child(words)
    }
}

fn glyph(site: &str) -> Glyph {
    match site.split(' ').next().unwrap_or_default() {
        "Jira" => Glyph::Jira,
        "Confluence" => Glyph::Confluence,
        "GitHub" => Glyph::GitHub,
        "Figma" => Glyph::Figma,
        _ => Glyph::Link,
    }
}

impl Render for RelatedLinks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plus = parts::icon(
            "related-add",
            Glyph::Plus,
            t!("加一个链接", "Add a link"),
            cx,
        )
        .small()
        .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)));
        let head = h_flex()
            .justify_between()
            .pl_2()
            .child(
                div()
                    .text_xs()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(t!("相关资料", "Related links")),
            )
            .child(plus);
        let rows = self.rows.iter().enumerate();
        let rows: Vec<_> = rows.map(|(i, r)| Self::row(i, r, cx)).collect();
        v_flex()
            .id("related-links")
            .gap_0p5()
            .child(head)
            .children(rows)
            .children(
                self.adding
                    .as_ref()
                    .map(|(input, _)| div().px_2().pt_1().child(Input::new(input).small())),
            )
            .children(self.refused.clone().map(|why| {
                div()
                    .id("related-refused")
                    .test_support()
                    .aria_label(SharedString::from(why.clone()))
                    .px_2()
                    .text_xs()
                    .text_color(Tone::Waiting.hsla(cx))
                    .child(why)
            }))
    }
}
