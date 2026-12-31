//! The line over each day of the chat, and the calendar a click on it opens, as in Slack: only days
//! with talk can be picked, and the chat goes to the first message of the one picked.

use std::collections::BTreeMap;

use captain_client::CallOptions;
use gpui_kit::component::button::Button;
use gpui_kit::component::calendar::{Calendar, CalendarEvent, CalendarState, Date as Picks};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, SharedString, Subscription,
    TestSupportExt as _, Window, div, px,
};
use jiff::civil::{Date, Weekday};
use serde_json::json;

use super::days;
use super::visit::Goal;
use crate::store::Store;
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::failed;

/// What came of the calendar.
#[derive(Debug, Clone)]
pub enum Picked {
    Day(Goal),
    Failed(String),
}

/// What the calendar opens under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    /// The line over this day.
    Line(Date),
    /// The button beside ⌘F's words, for when no line is in view.
    Button,
}

#[allow(missing_debug_implementations)] // holds entities
pub struct DayPick {
    store: Entity<Store>,
    at: Option<Under>,
    calendar: Option<(Entity<CalendarState>, Subscription)>,
}

impl EventEmitter<Picked> for DayPick {}

impl DayPick {
    #[must_use]
    pub fn new(store: Entity<Store>) -> Self {
        Self {
            store,
            at: None,
            calendar: None,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.at = None;
        self.calendar = None;
        cx.notify();
    }

    /// The days are read each time: there is a new one every day.
    fn open(&mut self, at: Under, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        self.at = Some(at);
        let store = self.store.read(cx);
        let days = store.call("captain.days", &json!({}), &CallOptions::default(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = days.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.at != Some(at) {
                    return;
                }
                match reply {
                    Ok(reply) => this.show(at, days::read(&reply), window, cx),
                    Err(e) => {
                        this.close(cx);
                        cx.emit(Picked::Failed(failed(
                            t!("打开日历", "Open the calendar"),
                            &e,
                        )));
                    }
                }
            });
        })
        .detach();
    }

    fn show(
        &mut self,
        at: Under,
        days: BTreeMap<Date, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first: BTreeMap<Date, String> = days.clone();
        let state = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx);
            // On the month of the day clicked, that day filled.
            if let Under::Line(day) = at {
                state.set_date(day, window, cx);
            }
            state.set_disabled_matcher(move |d: &Date| !days.contains_key(d), window, cx);
            state
        });
        let picked = cx.subscribe(&state, move |this, _, ev: &CalendarEvent, cx| {
            let CalendarEvent::Selected(picks) = ev;
            let Picks::Single(Some(day)) = *picks else {
                return;
            };
            if let Some(id) = first.get(&day).cloned() {
                this.close(cx);
                cx.emit(Picked::Day(Goal::Day { day, id }));
            }
        });
        self.calendar = Some((state, picked));
        cx.notify();
    }
}

/// The line over the messages of `day`.
pub fn line(pick: &Entity<DayPick>, day: Date, cx: &App) -> AnyElement {
    let label = SharedString::from(days::label(day, days::today()));
    let rule = || div().flex_1().h(px(1.)).bg(Tone::Border.hsla(cx));
    let button = parts::quiet(
        SharedString::from(format!("captain-day-{day}")),
        label.clone(),
    )
    .small()
    .text_color(Tone::Muted.hsla(cx))
    .dropdown_caret(true)
    .accessibility_label(label)
    .tooltip(t!("跳到别的日期", "Jump to another date"));
    h_flex()
        .id(SharedString::from(format!("captain-day-line-{day}")))
        .test_support()
        .w_full()
        .gap_2()
        .child(rule())
        .child(popover(pick, Under::Line(day), button, cx))
        .child(rule())
        .into_any_element()
}

/// Picks a day with no line in view.
pub fn button(pick: &Entity<DayPick>, cx: &App) -> impl IntoElement {
    let button = parts::icon(
        "captain-find-day",
        Glyph::Calendar,
        t!("跳到某一天", "Jump to a date"),
        cx,
    );
    popover(pick, Under::Button, button, cx)
}

fn popover(pick: &Entity<DayPick>, under: Under, button: Button, cx: &App) -> Popover {
    let open = pick.read(cx);
    let calendar = open.calendar.as_ref().filter(|_| open.at == Some(under));
    let calendar = calendar.map(|(state, _)| state.clone());
    let changed = pick.clone();
    Popover::new(SharedString::from(match under {
        Under::Line(day) => format!("captain-day-pick-{day}"),
        Under::Button => "captain-day-pick".to_owned(),
    }))
    .trigger(button)
    .open(calendar.is_some())
    .on_open_change(move |open, window, cx| {
        changed.update(cx, |p, cx| {
            if *open {
                p.open(under, window, cx);
            } else {
                p.close(cx);
            }
        });
    })
    .appearance(false)
    .content(move |_, _, cx| {
        let calendar = calendar.as_ref();
        div()
            .id("captain-calendar")
            .test_support()
            .rounded_lg()
            .shadow_lg()
            .bg(Tone::Surface.hsla(cx))
            .children(calendar.map(|s| Calendar::new(s).first_day_of_week(Weekday::Monday)))
    })
}
