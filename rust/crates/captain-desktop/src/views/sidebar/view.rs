//! The sidebar's GPUI view: Home, the main tasks (the current one
//! unfolded, #418; drawn in `tasks`), and 资料 / 连接器 / 归档 / 设置 at the bottom. A click on a
//! task opens its page; the triangle folds its tree. The selection follows the page shown, so
//! going to a task from anywhere unfolds its tree here, and one pill slides to its row. It is the
//! only task tree beside a task's terminal (Luke 12/21), so its rows carry the waits, progress
//! and cost the page's own list had.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Entity, FontWeight, Pixels, Rems, ScrollHandle, SharedString, Size, Subscription,
    TestSupportExt as _, Window, canvas, div, px, rems, size,
};
use std::collections::{HashMap, HashSet};

use self::tasks::{Pill, Place};
use super::kept;
use super::rows::Rows;
use super::unseen::Unseen;
use crate::app::here::Here;
use crate::app::nav::{self, Nav};
use crate::app::routes::Route;
use crate::store::Store;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::lessons::waiting;
use crate::views::library::{self, Shelf};
use crate::views::lookouts::group;
use crate::views::problem::was_offline;
use crate::views::settings::browser;
use crate::{t, tf};

mod done;
mod end_pr;
mod pr_list;
pub mod prs;
mod tasks;
mod under;

/// How long a menu pick's outcome stays under the tasks.
const NOTICE_FOR: std::time::Duration = std::time::Duration::from_secs(6);
/// The app's bundled icons have none.
const HOUSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linejoin="round"><path d="M3 10.8 12 3l9 7.8V21h-6v-6H9v6H3z"/></svg>"##;
/// From the top: Home and the 任务 heading, which stay, then the tasks, which scroll.
/// Every length here is what it is at the normal text size; [`sized`] makes it follow the size the
/// person chose, so that a row still holds its text.
const HOME: f32 = 36.;
const HEADING: f32 = 42.;
const TASKS: f32 = HOME + HEADING;

/// The normal rem size.
const REM: f32 = 16.;

fn sized(length: f32) -> Rems {
    rems(length / REM)
}

/// How many times larger than normal the text is.
fn text_scale(window: &Window) -> f32 {
    f32::from(window.rem_size()) / REM
}

#[allow(missing_debug_implementations)] // holds entities
pub struct Sidebar {
    store: Entity<Store>,
    nav: Entity<Nav>,
    rows: Rows,
    /// The person came back, and the tasks are not in their new order yet.
    regroup: bool,
    unseen: Unseen,
    prs: prs::TaskPrs,
    parts: end_pr::TaskParts,
    pr_list: pr_list::PrList,
    /// The main task of the page, and whether it was news when the page opened: it keeps its place
    /// until the person leaves, or its row would go from under the pointer.
    page: Option<(String, bool)>,
    /// The news the number of waiting lessons was last read for.
    lessons_at: Option<u64>,
    /// How the last menu pick went: the text, and whether it failed.
    notice: Option<(String, bool)>,
    /// The task a failure is about: once it is archived or deleted, the failure is over.
    notice_about: Option<String>,
    /// The task row under the pointer: only it shows its cost.
    hovered: Option<String>,
    /// The row right-clicked last: its name would cover the menu's first entries.
    pressed: Option<String>,
    scroll: ScrollHandle,
    /// The room the task list has, as last laid out.
    room: Size<Pixels>,
    /// How far each tree on screen is open, 0 to 1, as last drawn.
    shares: HashMap<String, f32>,
    /// Where each main task works, if not all work in one place, and those that only this tells
    /// from another one of the same name.
    places: HashMap<String, String>,
    namesakes: HashSet<String>,
    pill: Pill,
    /// The task of the page, and whether its row still has to be scrolled into view.
    on: Option<String>,
    reveal: bool,
    _subs: Vec<Subscription>,
}

/// Why the page of a task closed by itself.
fn closed(gone: &nav::Gone) -> String {
    let title = &gone.title;
    match &gone.into {
        Some(into) => tf!(
            "「{title}」并入了「{into}」，已转到那一页",
            "“{title}” was merged into “{into}”, which is open now"
        ),
        None => tf!(
            "「{title}」已被归档或删除，它的页面关了",
            "“{title}” was archived or deleted, so its page closed"
        ),
    }
}

/// The same with what the person was writing there.
fn lost_words(gone: &nav::Gone) -> Option<String> {
    let (title, w) = (&gone.title, gone.words.as_ref()?);
    Some(match &gone.into {
        Some(into) => tf!(
            "「{title}」并入了「{into}」，刚才写的没有存：{w}",
            "“{title}” was merged into “{into}”; what you wrote was not saved: {w}"
        ),
        None => tf!(
            "「{title}」已被归档或删除，刚才写的没有存：{w}",
            "“{title}” was archived or deleted; what you wrote was not saved: {w}"
        ),
    })
}

impl Sidebar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (store, nav) = (nav::store(cx), nav::navigator(cx));
        let subs = vec![
            cx.observe(&store, |this, store, cx| {
                let data = store.read(cx).data();
                let on_a_task = matches!(this.nav.read(cx).current(), Route::Task { .. });
                for root in this.unseen.update(data) {
                    this.rows.grew(data, &root, on_a_task);
                }
                if (this.notice_about.as_ref()).is_some_and(|id| data.node(id).is_none()) {
                    this.notice_about = None;
                    this.notice = None;
                }
                if data.connected {
                    this.notice.take_if(|(text, _)| was_offline(text));
                    // Lessons have no topic: the daemon notes on the task that it read it.
                    let news = Some(data.news("task.logged"));
                    if news != this.lessons_at {
                        this.lessons_at = news;
                        waiting::load(cx);
                    }
                }
                this.sort_done(cx);
                this.read_prs(cx);
                this.refresh_prs(cx);
                this.read_parts(false, cx);
                cx.notify();
            }),
            cx.observe(&nav, |this, nav, cx| {
                this.drop_prs();
                this.turn_page(nav.read(cx).current().clone(), cx);
                if let Route::Task { id, .. } = nav.read(cx).current().clone() {
                    this.follow(&id, cx);
                }
                this.sort_done(cx);
                this.read_parts(false, cx);
                cx.notify();
            }),
            cx.observe_global::<waiting::Waiting>(|_, cx| cx.notify()),
            cx.observe_global::<Here>(|this, cx| {
                this.regroup = true;
                this.sort_done(cx);
                cx.notify();
            }),
            cx.subscribe(&nav, |this, _, gone: &nav::Gone, cx| {
                if let Some(text) = lost_words(gone) {
                    // Stays until it is closed: the only place that still has the words.
                    this.notice_about = None;
                    this.notice = Some((text, true));
                    cx.notify();
                    return;
                }
                this.say("", closed(gone), false, cx);
            }),
        ];
        crate::app::task_keys::follow(cx.entity().downgrade(), cx);
        let kept = kept::load(cx);
        let mut unseen = kept.seen.map_or_else(Unseen::default, Unseen::since);
        unseen.update(store.read(cx).data());
        let mut rows = Rows::default();
        rows.done.open = kept.open;
        let mut this = Self {
            store,
            nav,
            rows,
            regroup: cx.has_global::<Here>(),
            unseen,
            prs: prs::TaskPrs::default(),
            parts: end_pr::TaskParts::default(),
            pr_list: pr_list::PrList::default(),
            page: None,
            lessons_at: None,
            notice: None,
            notice_about: None,
            hovered: None,
            pressed: None,
            scroll: ScrollHandle::new(),
            // A first guess, so that the first frame is nearly right.
            room: size(px(crate::app::sidebar_width::DEFAULT - 16.), px(600.)),
            shares: HashMap::new(),
            places: HashMap::new(),
            namesakes: HashSet::new(),
            pill: Pill::default(),
            on: None,
            reveal: false,
            _subs: subs,
        };
        this.sort_done(cx);
        this.read_prs(cx);
        this.look_at_prs(cx);
        this
    }

    fn notice(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        self.notice.clone().map(|(text, err)| {
            parts::closable(
                "sidebar-notice",
                div()
                    .id("sidebar-notice")
                    .test_support()
                    .aria_label(SharedString::from(text.clone()))
                    .px_3()
                    .text_xs()
                    .text_color(if err { Tone::Caution } else { Tone::Muted }.hsla(cx))
                    .child(text),
                err,
                cx.listener(|this, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                }),
                cx,
            )
        })
    }

    /// Shows how a menu pick went. It goes after a while (#604: it read as the task's state long
    /// after the fact); a failure stays until it is closed, the next pick, or its task is gone.
    /// Empty words take a waiting line away.
    pub fn say(&mut self, task: &str, text: String, failed: bool, cx: &mut Context<Self>) {
        self.notice_about = failed.then(|| task.to_owned());
        self.notice = (!text.is_empty()).then(|| (text.clone(), failed));
        cx.notify();
        if failed || browser::is_pending(&text) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if this.notice.as_ref().is_some_and(|(t, _)| *t == text) {
                    this.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The page moved to task `id`: select it, unfold its main task, and it is no longer news.
    fn follow(&mut self, id: &str, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let d = store.data();
        if d.node(id).is_some() {
            self.rows.go(d, id);
            if self.on.as_deref() != Some(id) {
                self.on = Some(id.to_owned());
                self.reveal = true;
            }
            let root = d.root_of(id).to_owned();
            self.unseen.seen(&root);
        }
    }

    /// Where the task in the next row opens, or in the one over it. From a page that is no task's,
    /// back to the task the person was on.
    #[must_use]
    pub fn beside(&self, down: bool, cx: &App) -> Option<Route> {
        let d = self.store.read(cx).data();
        let to = match self.nav.read(cx).current() {
            Route::Task { id, .. } => self.rows.beside(d, id, down)?,
            _ => self.rows.selected(d)?,
        };
        Some(Route::opening(d, &to.id))
    }

    /// The row over the tasks. The pill marks it on its page.
    fn home(cx: &App) -> impl IntoElement + use<> {
        let label = t!("主页", "Home");
        h_flex()
            .id("sidebar-home")
            .test_support()
            .aria_label(label)
            .h(sized(HOME))
            .px(sized(10.))
            .gap(sized(9.))
            .rounded_md()
            .cursor_pointer()
            .text_size(sized(14.))
            .font_weight(FontWeight::MEDIUM)
            .hover(|s| s.bg(Tone::Selected.hsla(cx).opacity(0.5)))
            .on_click(|_, _, cx| nav::go(Route::Home, cx))
            .child(Icon::default().data(HOUSE).size(sized(14.)))
            .child(label)
    }

    fn heading(route: &Route, cx: &App) -> impl IntoElement + use<> {
        h_flex()
            .h(sized(HEADING))
            .pt_3()
            .pl(sized(10.))
            .pr(sized(2.))
            .text_xs()
            .text_color(Tone::Muted.hsla(cx))
            .child(div().flex_1().child(t!("任务", "Tasks")))
            .map(|h| {
                let new =
                    parts::icon_for_keys("sidebar-new", Glyph::New, t!("新任务", "New task"), cx)
                        .xsmall()
                        .on_click(|_, _, cx| nav::go(Route::NewTask, cx));
                // On that page the tooltip lay over its box and said nothing new.
                if *route == Route::NewTask {
                    h.child(new)
                } else {
                    h.child(parts::with_keys(
                        "sidebar-new-keys",
                        new,
                        t!("开一个新任务", "Start a new task"),
                        parts::key(crate::app::shell::KEYS[0]),
                    ))
                }
            })
    }

    /// The fixed pages under the task list, as pictures side by side (Luke 12/29): four names were
    /// as wide as the sidebar.
    fn pages(route: &Route, cx: &App) -> impl IntoElement {
        let page = |id: &'static str, glyph: Glyph, name: &'static str, count, on, to: Route| {
            parts::page_icon(id, glyph, name, count, on, cx, move |_, _, cx| {
                nav::go(to.clone(), cx);
            })
            .flex_1()
        };
        let waiting = waiting::count(cx);
        // Straight to what waits.
        let shelf = if waiting == 0 {
            Shelf::Knowledge
        } else {
            Shelf::Lessons
        };
        h_flex()
            .flex_none()
            .gap_1()
            .border_t_1()
            .border_color(Tone::Border.hsla(cx))
            .pt_1()
            .child(page(
                "sidebar-library",
                Glyph::Library,
                library::name(),
                waiting,
                Shelf::of(route).is_some(),
                shelf.route(),
            ))
            .child(page(
                "sidebar-connectors",
                Glyph::Connectors,
                t!("连接器", "Connectors"),
                0,
                *route == Route::Connectors,
                Route::Connectors,
            ))
            .child(page(
                "sidebar-archive",
                Glyph::Past,
                t!("归档", "Archive"),
                0,
                *route == Route::Archive,
                Route::Archive,
            ))
            .child(page(
                "sidebar-settings",
                Glyph::Settings,
                t!("设置", "Settings"),
                0,
                *route == Route::Settings,
                Route::Settings,
            ))
    }

    /// Takes the room of the task list each time it is laid out, and draws again when it
    /// changed: how many lines a title needs and which rows are in view depend on it.
    fn measured(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (this, before) = (cx.entity().downgrade(), self.room);
        canvas(
            move |bounds, window, cx| {
                if bounds.size != before {
                    // A redraw asked for while drawing is dropped.
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |s, cx| {
                            s.room = bounds.size;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = self.nav.read(cx).current().clone();
        let tasks = self.tasks(&route, window, cx);
        let chosen = match &route {
            Route::Home => Some(("home".to_owned(), Place::new(0., HOME))),
            _ => tasks.chosen,
        };
        let pill = self.pill.draw(chosen, window, cx);
        let watched = &self.store.read(cx).data().lookouts;
        let under = group::height(watched);
        let lookouts = group::group(watched, &route, sized, window, cx);
        v_flex()
            .id("sidebar-list")
            .size_full()
            .p_2()
            .gap_1()
            .bg(Tone::Surface.hsla(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    // Not in the list: it also slides between Home and a task.
                    .children(pill)
                    .child(Self::home(cx))
                    .child(Self::heading(&route, cx))
                    .child(
                        // By the same length as the pill, or the two round to different pixels.
                        div()
                            .absolute()
                            .top(sized(TASKS))
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .child(self.measured(cx))
                            .child(
                                div()
                                    .id("sidebar-scroll")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(sized(tasks.height + under))
                                            .children(tasks.rows)
                                            .children(lookouts.map(|l| {
                                                let at = sized(tasks.height);
                                                div().absolute().top(at).w_full().child(l)
                                            })),
                                    ),
                            ),
                    ),
            )
            .children(self.draw_prs(cx))
            .children(self.notice(cx))
            .child(Self::pages(&route, cx))
    }
}
