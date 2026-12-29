//! `Route::Archive`: archived main tasks with their trees. 恢复 brings one back; 删除 first asks
//! the daemon what a delete would take (dry run), shows it under the row, and only the button
//! there deletes for good; uncommitted files are then named and asked about in a dialog. The list
//! is fetched with `task.tree --includeArchived` (the store's cache leaves archived tasks out) and
//! refetched when the store sees task events.

use std::rc::Rc;
use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, ClickEvent, Context, Entity, FocusHandle, FontWeight, Global, KeyDownEvent,
    ScrollHandle, SharedString, Subscription, Task, TestSupportExt as _, WeakEntity, Window, div,
    px,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::model::{Act, Archive, entries};
use crate::app::nav;
use crate::app::routes::Route;
use crate::app::strip;
use crate::store::Changed;
use crate::store::model::Node;
use crate::ui::glyph::Glyph;
use crate::ui::tone::Tone;
use crate::ui::{motion, parts, scroll};
use crate::views::call::failed;
use crate::views::library::view::on_typing;
use crate::views::problem::was_offline;
use crate::views::task::forms_view::Send;
use crate::views::task::leftovers::{self, Left};
use crate::views::task::leftovers_view;
use crate::views::task::menu::calls::Call;
use crate::views::task::{still_ships, still_ships_view};
use crate::{t, tf};

pub struct ArchivePage {
    state: Archive,
    /// The last question asked, still drawn while it folds away.
    asked: Option<(String, String)>,
    /// Has the keyboard while a delete is asked about, so that Esc takes the question back.
    focus: FocusHandle,
    /// How far the page is scrolled.
    scroll: ScrollHandle,
    /// Read at least once: "no archived tasks" beside "could not be read" was untrue.
    loaded: bool,
    reading: Reading,
    rows: usize,
    search: Entity<InputState>,
    _follow: [Subscription; 3],
}

/// What ⌘K was asked for and sent on to this page, until the page has it in its search box.
#[derive(Default)]
struct Wanted(String);

impl Global for Wanted {}

/// Opens the page with the archived tasks that have `words` in a name.
pub fn find(words: &str, cx: &mut App) {
    cx.set_global(Wanted(words.trim().to_owned()));
    nav::go(Route::Archive, cx);
}

/// Rows drawn at first, and with each press on "more". Every row is laid out for each frame.
const ROWS: usize = 100;
/// Up to this many entries are seen at a glance and get no search box.
const FEW: usize = 8;
/// Between two reads that nobody asked for. With a year of archived tasks one takes the daemon
/// up to half a second, and working agents change something all the time.
const REST: Duration = Duration::from_secs(3);

/// One read at a time.
#[derive(Default)]
struct Reading {
    on_its_way: bool,
    /// Something changed since the last one was asked for.
    stale: bool,
    /// The person changed something while one was on its way: the next one follows at once.
    at_once: bool,
    rest: Option<Task<()>>,
}

impl std::fmt::Debug for ArchivePage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArchivePage")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// The page for `Route::Archive` (registered in `app/pages.rs`).
pub fn page(_: &Route, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| ArchivePage::new(window, cx)).into()
}

impl ArchivePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("搜索归档的任务", "Search the archive"))
        });
        let scroll = ScrollHandle::new();
        let store = nav::store(cx);
        // Archived elsewhere (sidebar, Captain, the tree menu): keep the list current.
        let follow = cx.subscribe(&store, |p, store, _: &Changed, cx| {
            if store.read(cx).data().connected {
                p.state.notice.take_if(|text| was_offline(text));
            }
            p.reading.stale = true;
            if p.reading.rest.is_none() && !p.reading.on_its_way {
                p.load(cx);
            }
        });
        let typing = on_typing(&search, &scroll, cx);
        let wanted = cx.observe_global_in::<Wanted>(window, Self::take_wanted);
        let mut page = Self {
            state: Archive::default(),
            asked: None,
            focus: cx.focus_handle(),
            scroll,
            loaded: false,
            reading: Reading::default(),
            rows: ROWS,
            search,
            _follow: [follow, typing, wanted],
        };
        page.take_wanted(window, cx);
        page.load(cx);
        page
    }

    #[must_use]
    pub fn state(&self) -> &Archive {
        &self.state
    }

    fn take_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only looked at first: taking it tells the observers, this page among them, once more.
        if cx.try_global::<Wanted>().is_none_or(|w| w.0.is_empty()) {
            return;
        }
        let words = std::mem::take(&mut cx.global_mut::<Wanted>().0);
        self.search
            .update(cx, |s, cx| s.set_value(words, window, cx));
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.reading.on_its_way {
            self.reading.at_once = true;
            return;
        }
        self.reading.stale = false;
        self.reading.on_its_way = true;
        let params = json!({"depth": 32, "includeArchived": true, "maxText": 0});
        let task = nav::store(cx)
            .read(cx)
            .call("task.tree", &params, &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |p, cx| {
                p.reading.on_its_way = false;
                p.reading.rest = Some(Self::rest(cx));
                match res {
                    Ok(v) => {
                        p.loaded = true;
                        p.state.set(entries(&parse(&v)));
                    }
                    Err(e) => {
                        p.state.notice = Some(failed(t!("读归档", "Loading archive"), &e));
                    }
                }
                if std::mem::take(&mut p.reading.at_once) {
                    p.load(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn rest(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |p, cx| {
                p.reading.rest = None;
                if p.reading.stale {
                    p.load(cx);
                }
            });
        })
    }

    fn act(&mut self, act: Act, window: &Window, cx: &mut Context<Self>) {
        // The last result belongs to the last action; leaving it up read as this one's (Mac mini).
        self.state.notice = None;
        let title = |p: &Self, id: &str| p.state.title(id);
        let (method, params, opts, ok) = match &act {
            Act::Restore(id) => (
                "task.unarchive",
                json!({"id": id}),
                CallOptions::default(),
                tf!("已恢复「{}」", "Restored “{}”", title(self, id)),
            ),
            Act::Preview(id) => (
                "task.delete",
                json!({"id": id}),
                CallOptions {
                    dry_run: true,
                    ..CallOptions::default()
                },
                String::new(),
            ),
            Act::Delete(id) | Act::Discard(id) => (
                "task.delete",
                if matches!(act, Act::Discard(_)) {
                    json!({"id": id, "force": true})
                } else {
                    json!({"id": id})
                },
                CallOptions {
                    confirmed: true,
                    ..CallOptions::default()
                },
                tf!("已彻底删除「{}」", "Deleted “{}” for good", title(self, id)),
            ),
        };
        let task = nav::store(cx).read(cx).call(method, &params, &opts, cx);
        let sent = Call::new(method, params, "");
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let res = task.await;
            if let (Act::Delete(id), Err(e)) = (&act, &res)
                && let Ok(Some(left)) =
                    this.update(cx, |_, cx| leftovers::of(e, nav::store(cx).read(cx).data()))
            {
                let _ = cx.update_window(window, |_, window, cx| {
                    Self::ask(this.clone(), id.clone(), left, window, cx);
                });
                return;
            }
            // A dry run may say it too; nothing is deleted yet then.
            let ships = match (&act, &res) {
                (Act::Delete(_) | Act::Discard(_), Ok(v)) => still_ships::of(v),
                _ => None,
            };
            let _ = this.update(cx, |p, cx| {
                // After a failure nothing changed here, and a reload that fails too would replace
                // why this one did (Mac mini: "Loading archive failed" after a restore).
                let reload = res.is_ok() && !matches!(act, Act::Preview(_));
                match (&act, res) {
                    (Act::Preview(id), Ok(v)) => {
                        p.state.armed_with(id, &v);
                        p.asked.clone_from(&p.state.armed);
                    }
                    (Act::Restore(id), Ok(_)) => {
                        let id = id.clone();
                        strip::done(ok, move |cx| archive_again(&id, cx), cx);
                    }
                    (_, Ok(_)) => strip::say(ok, cx),
                    (Act::Restore(_), Err(e)) => {
                        p.state.notice = Some(failed(t!("恢复", "Restore"), &e));
                    }
                    (_, Err(e)) => p.state.notice = Some(failed(t!("删除", "Delete"), &e)),
                }
                if reload {
                    p.load(cx);
                }
                cx.notify();
            });
            if let Some(ships) = ships {
                let _ = cx.update_window(window, |_, window, cx| {
                    still_ships_view::open(&ships, &sent, window, cx);
                });
            }
        })
        .detach();
    }

    /// The files a delete would lose, and whether they may go.
    fn ask(page: WeakEntity<Self>, id: String, left: Vec<Left>, window: &mut Window, cx: &mut App) {
        let call = Call::new("task.delete", json!({"id": id}), "");
        let discard: Send = Rc::new(move |_, window, cx| {
            let act = Act::Discard(id.clone());
            let _ = page.update(cx, |p, cx| p.act(act, window, cx));
        });
        leftovers_view::open(left, &call, discard, window, cx);
    }

    fn entry(
        &self,
        i: usize,
        (now, words): (i64, &str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let e = &self.state.entries[i];
        let id = e.root.id.clone();
        let open = self.state.armed.as_ref().is_some_and(|(a, _)| *a == id);
        let asked = self.asked.as_ref().filter(|(a, _)| *a == id);
        let question = asked.map(|(_, sum)| Self::question(&id, sum, cx).into_any_element());
        let question = question.map(|q| {
            let fold = SharedString::from(format!("archive-fold-{id}"));
            motion::fold(fold, open, window, cx, move |_, _| q)
        });
        let mut meta = e.meta(now);
        if let Some(title) = e.found_in(words) {
            meta.push_str(&tf!(" · 里面有「{title}」", " · with “{title}” in it"));
        }
        let (rid, did) = (id.clone(), id.clone());
        let group = SharedString::from(format!("archived-{id}"));
        v_flex()
            .id(group.clone())
            .group(group.clone())
            .test_support()
            .aria_label(SharedString::from(e.root.title.clone()))
            .border_t_1()
            .border_color(Tone::Border.hsla(cx))
            .child(
                h_flex()
                    .py_3()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(e.root.title.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("archived-meta-{id}")))
                                    .test_support()
                                    .aria_label(SharedString::from(meta.clone()))
                                    .text_sm()
                                    .text_color(Tone::Muted.hsla(cx))
                                    .child(meta),
                            ),
                    )
                    .child(
                        parts::on_hover(
                            parts::icon(
                                SharedString::from(format!("restore-{id}")),
                                Glyph::Restore,
                                t!("恢复", "Restore"),
                                cx,
                            ),
                            group.clone(),
                        )
                        .on_click(parts::once(cx.listener(
                            move |p, _, window, cx| {
                                let act = p.state.restore(&rid);
                                p.act(act, window, cx);
                            },
                        ))),
                    )
                    .child(
                        parts::on_hover(
                            parts::icon(
                                SharedString::from(format!("delete-{id}")),
                                Glyph::Delete,
                                t!("删除", "Delete"),
                                cx,
                            ),
                            group,
                        )
                        .on_click(cx.listener(
                            move |p, ev: &ClickEvent, window, cx| {
                                // The rest of a double click must not take the question back.
                                if ev.click_count() > 1 {
                                    return;
                                }
                                if let Some(act) = p.state.ask(&did) {
                                    window.focus(&p.focus, cx);
                                    p.act(act, window, cx);
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .children(question)
    }

    /// What a delete would take, under its own row; the way back comes first. Its buttons stay
    /// left, clear of the rows' own: when a question above folds shut the list moves up, and the
    /// second press on a row's delete must not land on this one (Y27).
    fn question(id: &str, sum: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = tf!("{sum}。删了不能恢复。", "{sum}. This cannot be undone.");
        let card = v_flex()
            .id(SharedString::from(format!("armed-{id}")))
            .test_support()
            .aria_label(SharedString::from(text.clone()))
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .rounded_lg()
            .bg(Tone::Surface.hsla(cx))
            .child(text)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        parts::secondary("delete-keep", t!("不删了", "Keep it"), cx).on_click(
                            cx.listener(|p, _, _, cx| {
                                p.state.armed = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        parts::primary("delete-confirm", t!("彻底删除", "Delete for good"))
                            .on_click(cx.listener(|p, _, window, cx| {
                                if let Some(act) = p.state.confirm() {
                                    p.act(act, window, cx);
                                }
                            })),
                    ),
            );
        // Padding, not a margin: the fold measures this box, and a margin would be cut off.
        div().w_full().pb_3().child(card)
    }
}

/// Undo after a restore, with what the sidebar's archive sends; the task is back there, and shows it.
/// The page follows the store's event.
fn archive_again(id: &str, cx: &mut App) {
    let params = json!({"id": id, "stopRuns": true});
    let store = nav::store(cx);
    store.update(cx, |s, cx| s.archiving(id, cx));
    let sent = store
        .read(cx)
        .call("task.archive", &params, &CallOptions::default(), cx);
    let id = id.to_owned();
    cx.spawn(async move |cx| match sent.await {
        Ok(_) => store.update(cx, |s, cx| s.archived(&id, cx)),
        Err(e) => {
            store.update(cx, |s, cx| s.archive_failed(&id, cx));
            cx.update(|cx| strip::failed(failed(t!("归档", "Archive"), &e), cx));
        }
    })
    .detach();
}

pub(in crate::views) fn parse(v: &Value) -> Vec<Node> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Tree {
        nodes: Vec<Node>,
    }
    Tree::deserialize(v).unwrap_or_default().nodes
}

impl Render for ArchivePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = jiff::Timestamp::now().as_second();
        let words = self.search.read(cx).value();
        let words = words.trim();
        let all = self.state.entries.iter().enumerate();
        let found = all.filter(|(_, e)| e.matches(words));
        let found: Vec<usize> = found.map(|(i, _)| i).collect();
        let list: Vec<_> = found
            .iter()
            .take(self.rows)
            .map(|i| self.entry(*i, (now, words), window, cx).into_any_element())
            .collect();
        let search = (self.state.entries.len() > FEW || !words.is_empty()).then(|| {
            div()
                .w(px(260.))
                .child(Input::new(&self.search).id("archive-search"))
        });
        let empty = (self.loaded && list.is_empty()).then(|| {
            div()
                .id("archive-empty")
                .test_support()
                .py_8()
                .text_center()
                .text_color(Tone::Muted.hsla(cx))
                .child(if words.is_empty() {
                    t!("没有归档的任务", "No archived tasks").to_owned()
                } else {
                    tf!(
                        "归档里没有名字带「{words}」的任务",
                        "No archived task has “{words}” in its name"
                    )
                })
        });
        let left = found.len() - list.len();
        let more = (left > 0).then(|| {
            let text = tf!("再显示一些（还有 {left} 个）", "Show more ({left} left)");
            let more =
                parts::secondary("archive-more", text, cx).on_click(cx.listener(|p, _, _, cx| {
                    p.rows += ROWS;
                    cx.notify();
                }));
            h_flex().py_4().justify_center().child(more)
        });
        let notice = self.state.notice.clone().map(|text| {
            parts::closable(
                "archive-notice",
                div()
                    .id("archive-notice")
                    .test_support()
                    .aria_label(SharedString::from(text.clone()))
                    .text_sm()
                    .text_color(Tone::Caution.hsla(cx))
                    .child(text),
                true,
                cx.listener(|this, _, _, cx| {
                    this.state.notice = None;
                    cx.notify();
                }),
                cx,
            )
        });
        scroll::page(
            &self.scroll,
            div()
                .id("archive")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|p, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" && p.state.armed.take().is_some() {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .p_6()
                .text_color(Tone::Text.hsla(cx))
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(820.))
                        .mx_auto()
                        .child(
                            h_flex()
                                .pb_3()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xl()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t!("归档", "Archive")),
                                )
                                .children(search),
                        )
                        .children(notice.map(|n| div().pb_3().child(n)))
                        .children(empty)
                        .children(list)
                        .children(more),
                ),
        )
    }
}
