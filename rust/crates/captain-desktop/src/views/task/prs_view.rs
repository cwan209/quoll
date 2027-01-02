//! The list of a task's PRs: its title, where it stands and who is on it. It opens beside the line
//! under a main task in the sidebar, and is on the 产出 page among what the task made. (Until 12/29
//! it lay across every tab of the task page too.) What it says is [`super::prs`]'s.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use captain_client::CallOptions;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncApp, Context, Entity, SharedString, Subscription, Task,
    TestSupportExt as _, WeakEntity, Window, div, rems,
};
use serde_json::{Value, json};

use super::menu::calls::Call;
use super::pr_track;
use super::prs::{self, Act, Look, Pr, Prs, Row, Shape, Words};
use super::prs_again;
use super::prs_buttons::Pressed;
use super::prs_choices::Decided;
use super::prs_failed::Cards;
use crate::app::nav;
use crate::app::routes::Route;
use crate::store::Store;
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::status_ring::{Ring, StatusRing};
use crate::ui::tone::Tone;
use crate::views::asks::held;

/// A poll that finds nothing new sends no event, and "checked 1 min ago" goes stale by itself.
const AGAIN: Duration = Duration::from_secs(60);
/// Unfolded, a long list scrolls instead of pushing the page out (rems: it grows with the text).
const MOST_HIGH: f32 = 24.;
/// The mark and the gap after it, so that a note starts under the state (rems).
const MARK_WIDE: f32 = 1.375;

pub struct PrStrip {
    pub(super) store: Entity<Store>,
    /// The page's task.
    pub(super) task: String,
    pub(super) prs: Prs,
    look: Look,
    /// The PRs it already looked for by itself since the page opened.
    looked: HashSet<String>,
    open: bool,
    /// Beside the sidebar: all of them, and the cards of failures stay where they are.
    pub(super) beside: bool,
    /// Its page is on screen.
    pub(super) here: bool,
    pub(super) cards: Cards,
    pub(super) pressed: Pressed,
    pub(super) decided: Decided,
    /// Counts the reads, so a slow one never lands on a newer one.
    reads: u64,
    /// The store's news when it was last read.
    at: Option<u64>,
    _clock: Task<()>,
    _answers: Subscription,
}

impl std::fmt::Debug for PrStrip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrStrip")
            .field("task", &self.task)
            .field("prs", &self.prs)
            .finish_non_exhaustive()
    }
}

fn now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

impl PrStrip {
    #[must_use]
    pub fn new(store: Entity<Store>, task: String, cx: &mut Context<Self>) -> Self {
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AGAIN).await;
                let read = this.update(cx, |this, cx| {
                    if this.here && !this.prs.items.is_empty() {
                        this.fetch(cx);
                    }
                });
                if read.is_err() {
                    return;
                }
            }
        });
        // An answer that did not go through brings its buttons back.
        let answers = held::answers(cx);
        let answers = cx.observe(&answers, |this, _, cx| {
            this.take_cards(cx);
            cx.notify();
        });
        // A page closed while its strip had a card must not hide that card for ever.
        let strip = cx.entity_id();
        cx.on_release(move |_, cx| held::in_strip(strip, [], cx))
            .detach();
        Self {
            store,
            task,
            prs: Prs::default(),
            look: Look::default(),
            looked: HashSet::new(),
            open: false,
            beside: false,
            here: false,
            cards: Cards::default(),
            pressed: Pressed::default(),
            decided: Decided::default(),
            reads: 0,
            at: None,
            _clock: clock,
            _answers: answers,
        }
    }

    /// The whole list, for the sidebar.
    #[must_use]
    pub fn beside(store: Entity<Store>, task: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(store, task, cx);
        this.beside = true;
        this.follow(true, cx);
        this
    }

    /// The store changed, or the page came or went: reads again if something about PRs did.
    pub fn follow(&mut self, here: bool, cx: &mut Context<Self>) {
        let came = here && !self.here;
        self.here = here;
        if !here {
            self.looked.clear();
            return self.take_cards(cx);
        }
        let data = self.store.read(cx).data();
        // A new PR comes with a subscription; "task" is a note about one, or a subtask's title.
        let news = ["source", "subscription", "ask", "run", "task"]
            .into_iter()
            .map(|kind| data.news(kind))
            .sum();
        if self.at.replace(news) != Some(news) || came {
            self.fetch(cx);
        }
        self.take_cards(cx);
    }

    #[must_use]
    pub const fn is_here(&self) -> bool {
        self.here
    }

    /// One is open on GitHub, as last read.
    #[must_use]
    pub fn not_in(&self) -> bool {
        self.prs.not_in()
    }

    #[must_use]
    pub fn has_rows(&self, cx: &App) -> bool {
        !self.rows(cx).is_empty()
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.reads += 1;
        let read = self.reads;
        let c = prs::fetch(&self.task);
        let got = self
            .store
            .read(cx)
            .call(c.method, &c.params, &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            // What is up stays up when the daemon does not answer.
            let Ok(v) = got.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.reads != read {
                    return;
                }
                let mut next = prs::read(&v);
                this.pressed.apply(&mut next);
                if this.prs != next {
                    let whys = |p: &prs::Prs| -> Vec<Option<String>> {
                        p.items.iter().map(|p| p.source_error.clone()).collect()
                    };
                    // The daemon has read again since: what it says is newer than our own try.
                    if whys(&this.prs) != whys(&next) {
                        this.look.failed = None;
                    }
                    this.prs = next;
                    this.take_cards(cx);
                    cx.notify();
                }
                if this.unread().any(|p| !this.looked.contains(&p.url)) {
                    this.look(cx);
                }
            });
        })
        .detach();
    }

    /// Looks at GitHub for the PRs nobody has read: with the sources that may read them,
    /// then, for one they say nothing about, by following it ([`pr_track`]). Once per PR for each
    /// time the page opens; 刷新状态 does it again.
    pub(super) fn look(&mut self, cx: &mut Context<Self>) {
        if self.look.busy {
            return;
        }
        self.look = Look {
            busy: true,
            failed: None,
        };
        let unread: Vec<String> = self.unread().map(|p| p.url.clone()).collect();
        self.looked.extend(unread);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let failed = Self::read_github(&this, cx).await.err();
            let _ = this.update(cx, |this, cx| {
                this.look = Look {
                    busy: false,
                    failed,
                };
                this.pressed.read_again();
                cx.notify();
            });
        })
        .detach();
    }

    /// `Err` is why nothing could be read.
    async fn read_github(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Result<(), String> {
        let list = Self::ask(this, Call::new("source.list", json!({}), ""), cx).await?;
        let mut failed = Ok(());
        for source in pr_track::readers(&list) {
            if let Err(e) = Self::ask(this, pr_track::poll_call(&source), cx).await {
                failed = Err(e);
            }
        }
        let left = Self::reread(this, cx).await?;
        if left.is_empty() || failed.is_err() {
            return failed;
        }
        for url in left {
            // Read again for each: following one PR changes what the next has to be added to.
            let list = Self::ask(this, Call::new("source.list", json!({}), ""), cx).await?;
            if let Some(add) = pr_track::follow_call(&list, &url) {
                Self::ask(this, add, cx).await?;
            }
        }
        let polled = Self::ask(this, pr_track::poll_call(pr_track::SOURCE), cx).await;
        Self::reread(this, cx).await?;
        polled.map(|_| ())
    }

    /// Reads `task.prs` again: the URLs still without a state or a reason.
    async fn reread(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Result<Vec<String>, String> {
        let task = this
            .update(cx, |this, _| this.task.clone())
            .map_err(|e| e.to_string())?;
        let v = Self::ask(this, prs::fetch(&task), cx).await?;
        this.update(cx, |this, cx| {
            this.reads += 1;
            this.prs = prs::read(&v);
            this.take_cards(cx);
            cx.notify();
            this.unread()
                .filter(|p| p.source_error.is_none())
                .map(|p| p.url.clone())
                .collect()
        })
        .map_err(|e| e.to_string())
    }

    async fn ask(this: &WeakEntity<Self>, c: Call, cx: &mut AsyncApp) -> Result<Value, String> {
        let got = this.update(cx, |this, cx| {
            let store = this.store.read(cx);
            store.call(c.method, &c.params, &CallOptions::default(), cx)
        });
        got.map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())
    }

    fn unread(&self) -> impl Iterator<Item = &Pr> {
        self.prs
            .items
            .iter()
            .filter(|p| p.status.is_none() && p.key.is_some())
    }

    pub(super) fn rows(&self, cx: &App) -> Vec<Row> {
        let data = self.store.read(cx).data();
        let title = |id: &str| data.node(id).map(|n| n.title.clone());
        let mut rows = prs::rows(&self.prs, &self.task, &title, &self.look, now_s());
        for r in &mut rows {
            prs_again::by_its_card(r, data);
        }
        rows
    }

    /// How many of `rows` are on screen.
    pub(super) fn up(&self, rows: &[Row]) -> usize {
        if self.open || self.beside {
            rows.len()
        } else {
            prs::shown(rows)
        }
    }

    pub(super) fn row(&self, n: usize, r: &Row, cx: &mut Context<Self>) -> AnyElement {
        let id = |what: &str| SharedString::from(format!("pr-{what}-{n}"));
        let going = self.pressed.under_way(r);
        let r = going.as_ref().unwrap_or(r);
        // What goes well needs no words: the rest of it is in the tooltip.
        let trouble = r.facts.iter().filter(|(_, tone)| *tone != Tone::Muted);
        let why = r.ask.as_ref().and(r.facts.first());
        let key = r.key.clone().map(|key| (key, Tone::Muted));
        let state = match r.state.1 {
            Tone::Muted if r.plain => (r.state.0.clone(), r.colour),
            _ => r.state.clone(),
        };
        let under = (key.iter().chain([&state]).chain(why))
            .chain(trouble)
            .chain(&r.doing);
        // A dot stays with the words before it, also where the next ones have a line of their own.
        let mut under = under.peekable();
        let mut said = Vec::new();
        while let Some(w) = under.next() {
            let dot = under.peek().is_some();
            let dot = dot.then(|| words(&("·".to_owned(), Tone::Muted), cx).flex_none());
            said.push(h_flex().min_w_0().gap_1().child(words(w, cx)).children(dot));
        }
        let known = v_flex()
            .id(id("known"))
            .flex_1()
            .min_w_0()
            .tooltip(parts::whole(r.whole()))
            .child(
                div()
                    .id(id("title"))
                    .test_support()
                    .truncate()
                    .text_sm()
                    .when(r.shape == Shape::Closed, |t| {
                        t.text_color(Tone::Muted.hsla(cx))
                    })
                    .child(r.name().to_owned()),
            )
            .child(
                h_flex()
                    .id(id("facts"))
                    .test_support()
                    .flex_wrap()
                    .gap_x_1()
                    .children(said),
            );
        let refresh = (r.refresh && !r.busy).then(|| {
            parts::icon(
                id("refresh"),
                Glyph::Refresh,
                t!("刷新状态", "Refresh status"),
                cx,
            )
            .xsmall()
            .on_click(cx.listener(|this, _, _, cx| this.look(cx)))
        });
        let act = match r.act.clone() {
            Act::Open(url) => parts::icon(
                id("open"),
                Glyph::External,
                t!("在浏览器打开", "Open in browser"),
                cx,
            )
            .on_click(move |_, _, cx| cx.open_url(&url)),
            Act::Handle(id_of, tab) => parts::secondary(id("handle"), t!("去处理", "Handle"), cx)
                .on_click(move |_, _, cx| {
                    let to = Route::Task {
                        id: id_of.clone(),
                        tab,
                    };
                    nav::go(to, cx);
                }),
            Act::Again(task) => self.again_button(id("again"), task, cx),
        };
        let first = h_flex()
            .gap_2()
            .child(drawn(id("mark"), r, cx))
            .child(known)
            .children(refresh)
            .children(self.press_buttons(n, r, cx))
            .child(act.xsmall());
        let note = r.note.as_ref().map(|(text, tone)| {
            div()
                .w_full()
                .pl(rems(MARK_WIDE))
                .whitespace_normal()
                .text_xs()
                .text_color(tone.hsla(cx))
                .child(text.clone())
        });
        let decided = match &r.act {
            Act::Open(url) if self.asks_about(r) => self.decided(url, cx),
            _ => None,
        };
        v_flex()
            .id(id("row"))
            .test_support()
            .aria_label(SharedString::from(r.label()))
            .px_1()
            .py_1p5()
            .child(first)
            .children(note)
            .children(decided)
            .into_any_element()
    }
}

/// A PR as GitHub draws it; a closed one steps back.
pub fn picture(shape: Shape, tone: Tone, cx: &App) -> Icon {
    let (glyph, seen) = match shape {
        Shape::Draft => (Glyph::PullRequestDraft, 1.),
        Shape::Open => (Glyph::PullRequest, 1.),
        Shape::Merged => (Glyph::PullRequestMerged, 1.),
        Shape::Closed => (Glyph::PullRequestClosed, 0.6),
    };
    let colour = tone.hsla(cx).opacity(seen);
    glyph.icon().flex_none().text_color(colour)
}

/// While somebody is at it, or without a PR, the ring says more than the shape.
fn drawn(id: SharedString, r: &Row, cx: &App) -> AnyElement {
    if r.busy || !matches!(r.act, Act::Open(_)) {
        StatusRing::new(id, mark(r)).into_any_element()
    } else {
        let picture = picture(r.shape, r.colour, cx);
        picture.size_3p5().into_any_element()
    }
}

/// The shape of a row's state, by what its colour means.
pub(super) fn mark(r: &Row) -> Ring {
    match r.state.1 {
        _ if r.busy => Ring::Running,
        Tone::Failed => Ring::Failed,
        Tone::Waiting => Ring::NeedsYou,
        Tone::Success | Tone::Merged => Ring::Done,
        Tone::Running => Ring::Running,
        _ => Ring::Todo,
    }
}

fn words((text, tone): &Words, cx: &App) -> gpui_kit::Div {
    div()
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(tone.hsla(cx))
        .child(text.clone())
}

impl Render for PrStrip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);
        if rows.is_empty() {
            return div().into_any_element();
        }
        let few = prs::shown(&rows);
        let hidden = rows.len() - few;
        let up = self.up(&rows);
        let lines: Vec<AnyElement> = rows[..up]
            .iter()
            .enumerate()
            .map(|(n, r)| self.block(n, r, cx).unwrap_or_else(|| self.row(n, r, cx)))
            .collect();
        let fold = (hidden > 0 && !self.beside).then(|| {
            let label = if self.open {
                t!("收起", "Fold").to_owned()
            } else {
                prs::more(&rows[few..])
            };
            parts::quiet("pr-more", label)
                .xsmall()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open = !this.open;
                    this.take_cards(cx);
                    cx.notify();
                }))
        });
        v_flex()
            .id("pr-strip")
            .test_support()
            .flex_none()
            .child(
                v_flex()
                    .id("pr-rows")
                    .max_h(rems(MOST_HIGH))
                    .overflow_y_scroll()
                    .children(lines),
            )
            .children(fold.map(|f| h_flex().child(f)))
            .into_any_element()
    }
}
