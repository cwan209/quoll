//! The conversation as chat bubbles (Luke 12/21: "说话要有泡泡、泡泡框组"): the person's on the
//! right, Captain's on the left, a run of messages from one side beside one avatar. While Captain
//! works, an empty Captain bubble stands where its answer will come and the face beside it looks
//! about (Luke 12/25), not a mark on the person's own message. Every message says when under its
//! bubble, small and muted; hovering it gives the full date and time.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use captain_protocol::ran::Ran;
use gpui_kit::component::bubble::{Bubble, BubbleContent, BubbleVariant};
use gpui_kit::component::message::MessageAlignment;
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, Rems, SharedString, StyleRefinement,
    TestSupportExt as _, Window,
    base::text::{TextView, TextViewStyle},
    div, relative, rems,
};

use super::attach;
use super::avatar;
use super::chat::{self, Line, Who};
use super::day_pick::{self, DayPick};
use super::list::Row;
use super::marks::{DONE, DOWN, EYES, GIVEN, UNCLEAR};
use super::pages;
use super::picture::{self, picture};
use super::quote::{self, OnQuote};
use super::ran;
use super::recall::Recall;
use super::refs;
use super::rich;
use super::run_block::{self, OnRun, Place};
use super::still::Still;
use super::view::away::Block;
use super::view::pr_list::Rest;
use crate::app::nav;
use crate::ui::diagram::with_opening_diagrams;
use crate::ui::parts;
use crate::ui::pictures;
use crate::ui::tone::Tone;
use crate::views::home::beside as panel;
use crate::views::lookouts::group::in_chat;
use crate::views::video::cover::cover;
use crate::{t, tf};

/// A click on a link in a message, with its destination.
pub type OnLink = Arc<dyn Fn(&SharedString, &mut App) + Send + Sync>;

/// The oldest messages are on screen.
pub type OnOldest = Box<dyn Fn(&mut App)>;

/// The widest bubble, of the space beside the avatar: about as wide as the 80 % of the panel
/// it had before there were avatars.
const WIDEST: f32 = 0.85;

/// What Captain's empty bubble says while it works.
#[derive(Debug)]
pub struct Thinking {
    pub text: String,
    /// Where to see more, once it takes long.
    pub hint: Option<&'static str>,
}

/// A click on one of the marks under Captain's message.
pub type OnMark = Arc<dyn Fn(&Line, &'static str, &mut Window, &mut App)>;

/// What a click beside a message's time does.
#[allow(missing_debug_implementations)] // holds closures
pub struct Marks {
    on_mark: OnMark,
    on_quote: OnQuote,
}

impl Marks {
    #[must_use]
    pub fn new(on_mark: OnMark, on_quote: OnQuote) -> Self {
        Self { on_mark, on_quote }
    }

    /// Message `i`'s marks. Those on one of Captain's are buttons, the ones not given yet seen on
    /// hover.
    fn of(&self, i: usize, row: &Row, cx: &App) -> Vec<AnyElement> {
        let (line, on) = (&row.line, &row.marks);
        if line.who == Who::You {
            return on.iter().map(|m| theirs(i, m, cx)).collect();
        }
        if quote::quote(line).is_none() {
            return Vec::new();
        }
        let (given, open): (Vec<_>, Vec<_>) = GIVEN.into_iter().partition(|m| on.contains(m));
        let given = given.into_iter().map(|m| (m, true));
        given
            .chain(open.into_iter().map(|m| (m, false)))
            .map(|(m, given)| self.button(i, line, m, given, cx))
            .collect()
    }

    fn button(
        &self,
        i: usize,
        line: &Line,
        mark: &'static str,
        given: bool,
        cx: &App,
    ) -> AnyElement {
        let (on, line) = (Arc::clone(&self.on_mark), line.clone());
        let (name, says) = match mark {
            DOWN => ("down", t!("不同意，先别做", "I disagree: hold off on this")),
            UNCLEAR => (
                "unclear",
                t!("没看懂，说简单点", "I don’t get it: say it more simply"),
            ),
            _ => (
                "thumb",
                t!(
                    "点赞，等于回一句「好的」",
                    "Thumbs-up: the same as replying “OK”"
                ),
            ),
        };
        let (state, tip) = if given {
            let again = t!("再点一次撤回", "click again to take it back");
            ("ed", SharedString::from(format!("{says} · {again}")))
        } else {
            ("", SharedString::from(says))
        };
        let button = pill(mark, given, cx)
            .id(SharedString::from(format!("captain-{name}{state}-{i}")))
            .test_support()
            .aria_label(tip.clone())
            .cursor_pointer()
            .when(given, |d| d.bg(Tone::Series(0).hsla(cx).opacity(0.3)))
            .on_click(move |ev: &ClickEvent, window, cx| {
                // The second half of a double click would take the mark back, or give another one:
                // the marks move as one is given.
                if ev.click_count() == 1 {
                    on(&line, mark, window, cx);
                }
            })
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
        div()
            .when(!given, |d| {
                d.opacity(0.).group_hover(hover_group(i), |s| s.opacity(1.))
            })
            .child(button)
            .into_any_element()
    }
}

/// A mark of Captain's on the person's message `i`.
fn theirs(i: usize, mark: &'static str, cx: &App) -> AnyElement {
    let (id, says) = match mark {
        EYES => ("captain-seen", t!("Quoll 看到了", "Quoll has seen this")),
        DONE => (
            "captain-done",
            t!("你交代的事做完了", "The work you asked for is done"),
        ),
        _ => ("captain-liked", t!("Quoll 收到了", "Quoll says OK")),
    };
    pill(mark, true, cx)
        .id(SharedString::from(format!("{id}-{i}")))
        .test_support()
        .aria_label(says)
        .tooltip(move |window, cx| Tooltip::new(says).build(window, cx))
        .into_any_element()
}

/// How tall a mark is, and the row under a bubble with or without one: the chat must not move as
/// marks come.
const MARK_HEIGHT: Rems = rems(1.25);

/// A reaction as group chats show it: the emoji and how many gave it, in a small rounded frame.
fn pill(mark: &'static str, given: bool, cx: &App) -> Div {
    h_flex()
        .h(MARK_HEIGHT)
        .px_2()
        .gap_1()
        .rounded_full()
        .bg(Tone::Surface.hsla(cx))
        .text_xs()
        .child(mark)
        .when(given, |d| {
            d.child(div().text_color(Tone::Muted.hsla(cx)).child("1"))
        })
}

/// The conversation at this moment, oldest first; with `thinking`, Captain's empty bubble last.
#[allow(missing_debug_implementations)] // holds closures
pub struct Shown {
    pub rows: Rc<[Row]>,
    pub thinking: Option<Thinking>,
    pub back: Recall,
    pub marks: Marks,
    pub on_run: OnRun,
    pub still: Still,
    pub past: Arc<HashMap<ran::Key, Ran>>,
    pub on_link: OnLink,
    /// Told when the oldest messages are laid out, while there are older ones to read.
    pub on_oldest: Option<OnOldest>,
    /// The same for the last ones of old chat the person went to.
    pub on_newest: Option<OnOldest>,
    pub to_newest: Arc<dyn Fn(&mut App)>,
    pub days: Entity<DayPick>,
    /// The way to the rest of Quoll's list of PRs.
    pub rest: Option<Rest>,
    /// What happened while the person was away.
    pub away: Option<Block>,
}

impl Shown {
    fn place(&self, row: &Row) -> Place {
        Place {
            message: row.md.entity_id(),
            turn: row.line.turn.clone(),
            on_run: Arc::clone(&self.on_run),
            still: self.still.clone(),
            past: Arc::clone(&self.past),
        }
    }

    /// The list's item `i`, with the news of an absence under the last message from before its end.
    pub fn item(&self, i: usize, window: &Window, cx: &mut App) -> AnyElement {
        let item = self.message(i, window, cx);
        let under = |b: &&Block| b.after == i + 1;
        let Some(news) = self.away.as_ref().filter(under).map(|b| b.draw(cx)) else {
            return item;
        };
        v_flex().w_full().child(item).child(news).into_any_element()
    }

    fn message(&self, i: usize, window: &Window, cx: &mut App) -> AnyElement {
        if let Some(on_oldest) = self.on_oldest.as_ref().filter(|_| i < pages::NEAR) {
            on_oldest(cx);
        }
        let last = i + pages::NEAR >= self.rows.len();
        if let Some(on_newest) = self.on_newest.as_ref().filter(|_| last) {
            on_newest(cx);
        }
        let covers = self.rows.get(i).map(|row| {
            let covers = row.videos.iter().enumerate();
            let covers = covers.map(|(n, v)| cover(&format!("captain-video-{i}-{n}"), v, cx));
            covers.collect::<Vec<_>>()
        });
        let cx = &*cx;
        let Some(row) = self.rows.get(i) else {
            let last = self.rows.last();
            let apart = last.is_none_or(|r| r.line.who != Who::Captain);
            let run = last.map_or(0, |r| r.run + 1);
            let bubble = self.thinking.as_ref().map(|t| placeholder(t, cx));
            let bubble = bubble.unwrap_or_else(|| div().into_any_element());
            // Its face is what says that it thinks, so it is there below Quoll's own words too.
            return beside(
                i,
                Who::Captain,
                apart,
                avatar::thinking(run, window),
                bubble,
            );
        };
        let line = &row.line;
        let now = now_secs();
        // The person's message on its way has no time yet: it is now.
        let at = line.at.unwrap_or(now);
        let quote = quote::button(i, line, hover_group(i), &self.marks.on_quote, cx);
        let mark = self.marks.of(i, row, cx);
        let back = self.back.hint(i, hover_group(i), cx);
        let store = nav::store(cx);
        let all = &store.read(cx).data().lookouts;
        let named = (line.who == Who::Captain).then(|| refs::lookouts(&line.text, all));
        let named = named.into_iter().flatten();
        let switches = named.map(|w| in_chat(&format!("chat-switch-{i}"), w, cx));
        let below = Below {
            rest: (self.rest.as_ref())
                .filter(|r| r.message == line.id)
                .map(|r| r.button(cx)),
            covers: covers.unwrap_or_default(),
            switches: switches.collect(),
            foot: foot(line.who, stamp(i, at, now, cx), mark, quote, back),
        };
        let bubble = v_flex()
            .w_full()
            .gap_1()
            .child(message(
                i,
                line,
                &row.md,
                below,
                self.place(row),
                &self.on_link,
                cx,
            ))
            .children(self.back.stopped(i, line, cx))
            .into_any_element();
        let face = if row.first {
            avatar::avatar(line.who, row.run, cx)
        } else {
            avatar::space()
        };
        let message = beside(i, line.who, row.first, face, bubble);
        let Some(day) = row.day else { return message };
        v_flex()
            .w_full()
            .when(i > 0, Styled::pt_4)
            .child(day_pick::line(&self.days, day, cx))
            .child(message)
            .into_any_element()
    }
}

fn align(who: Who) -> MessageAlignment {
    match who {
        Who::You => MessageAlignment::End,
        Who::Captain => MessageAlignment::Start,
    }
}

/// A bubble beside its sender's avatar, or the room of one: only the first of a run has it. The
/// others keep close to the first, in line; `apart` starts a new run.
fn beside(i: usize, who: Who, apart: bool, face: AnyElement, bubble: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .items_start()
        .gap_2()
        .when(i > 0, |d| if apart { d.pt_3() } else { d.pt_1() })
        .when(who == Who::You, Styled::flex_row_reverse)
        .child(face)
        .child(div().flex_1().min_w_0().child(bubble))
        .into_any_element()
}

/// When a message was sent, under its bubble: the wait between a question and its answer is
/// what the person looks for (Luke 12/21 "Add a timestamp to the messages").
fn stamp(i: usize, at: i64, now: i64, cx: &App) -> AnyElement {
    let short = chat::stamp(at, now);
    let full = SharedString::from(chat::full_stamp(at));
    div()
        .id(SharedString::from(format!("captain-time-{i}")))
        .test_support()
        .aria_label(SharedString::from(short.clone()))
        .text_xs()
        .text_color(Tone::Muted.hsla(cx))
        .opacity(0.8)
        .child(short)
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
        .into_any_element()
}

/// The pointer anywhere on message `i` shows its 引用 and 撤回.
fn hover_group(i: usize) -> SharedString {
    SharedString::from(format!("captain-msg-group-{i}"))
}

/// Links are blue: the theme gives them the text's colour. Its quote line is its border colour,
/// near black on a dark bubble (Mac mini 12/22).
pub fn text_style(cx: &App) -> TextViewStyle {
    crate::ui::markdown::style(cx)
        .with_link(Tone::Series(0).hsla(cx))
        .with_blockquote_style(StyleRefinement::default().border_color(Tone::Muted.hsla(cx)))
}

/// Under a bubble: its time at the sender's edge, then its marks, 引用 and the key that takes it back,
/// which comes and goes and so is where it moves none of the others.
fn foot(
    who: Who,
    time: AnyElement,
    marks: Vec<AnyElement>,
    quote: AnyElement,
    back: Option<AnyElement>,
) -> AnyElement {
    let row = h_flex().w_full().min_h(MARK_HEIGHT).px_1().pt_1().gap_1p5();
    match who {
        Who::You => row
            .justify_end()
            .children(back)
            .child(quote)
            .children(marks)
            .child(time),
        Who::Captain => row.child(time).children(marks).child(quote).children(back),
    }
    .into_any_element()
}

#[must_use]
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The person's side tinted blue, Captain's an outlined card: the theme's own bubble colours
/// were grey on grey in light mode and the panel's exact colour in dark mode (Mac mini 12/21).
fn surface(who: Who, cx: &App) -> (BubbleVariant, BubbleContent) {
    match who {
        Who::You => (
            BubbleVariant::Tinted,
            BubbleContent::new().bg(Tone::Series(0).hsla(cx).opacity(0.16)),
        ),
        Who::Captain => (
            BubbleVariant::Outline,
            BubbleContent::new().bg(parts::card_ground(cx)),
        ),
    }
}

/// What a message has under its words: the rest of a list and the covers of its videos in the bubble, below it the
/// switches it names and the foot.
struct Below {
    rest: Option<AnyElement>,
    covers: Vec<AnyElement>,
    switches: Vec<AnyElement>,
    foot: AnyElement,
}

fn message(
    i: usize,
    line: &Line,
    md: &Entity<TextViewState>,
    below: Below,
    place: Place,
    on_link: &OnLink,
    cx: &App,
) -> AnyElement {
    let Below {
        rest,
        covers,
        switches,
        foot,
    } = below;
    let (variant, content) = surface(line.who, cx);
    let on_link = Arc::clone(on_link);
    let (words, images) = attach::pictures(&line.text);
    // A table asks for next to no width of its own: a bubble sized to the words around it broke
    // every cell over several lines, with half the window empty beside it.
    let content = content.when(has_table(&words), Styled::w_full);
    div()
        .id(SharedString::from(format!("captain-msg-{i}")))
        .test_support()
        .group(hover_group(i))
        .aria_label(SharedString::from(tf!(
            "{}：{}",
            "{}: {}",
            line.who.label(),
            line.text
        )))
        .w_full()
        .flex()
        .flex_col()
        .child(
            Bubble::new()
                .alignment(align(line.who))
                .with_variant(variant)
                // gpui-kit's TextView measures its height before the bubble's shrink-to-fit
                // width is known: a long message got the height of fewer, wider lines and was
                // clipped mid-line (#816). Only a message that cannot wrap may shrink.
                .max_w(relative(WIDEST))
                .when(!fits_one_line(&words), |b| b.w(relative(WIDEST)))
                .content(content)
                .when(!words.is_empty(), |b| {
                    b.child(
                        div()
                            .id(SharedString::from(format!("captain-words-{i}")))
                            .test_support()
                            .child(
                                TextView::new(md)
                                    .style(text_style(cx))
                                    .markdown_extensions(with_opening_diagrams(
                                        run_block::extend(
                                            picture::extend(rich::extensions(), md.entity_id()),
                                            place,
                                        ),
                                        Arc::new(panel::show_diagram),
                                    ))
                                    .image_source(pictures::own(
                                        md.entity_id(),
                                        rich::image_source,
                                        cx,
                                    ))
                                    .on_link_click(move |url, ev, _, cx| {
                                        if !ev.is_right_click() {
                                            on_link(url, cx);
                                        }
                                    }),
                            ),
                    )
                })
                .children(rest)
                .children(images.into_iter().enumerate().map(|(n, image)| {
                    let file = pictures::file(md.entity_id(), &image.path, cx);
                    picture(&format!("captain-pic-{i}-{n}"), image, file)
                }))
                .when(!covers.is_empty(), |b| {
                    b.child(h_flex().flex_wrap().gap_2().py_1().children(covers))
                }),
        )
        .children(switches)
        .child(foot)
        .into_any_element()
}

/// A message short enough to stay on one line at the narrowest panel, so a bubble sized to it
/// measures right. Columns: a CJK character is two.
fn fits_one_line(text: &str) -> bool {
    const MAX_COLUMNS: usize = 24;
    !text.contains('\n')
        && text
            .chars()
            .map(|c| if c >= '\u{2E80}' { 2 } else { 1 })
            .sum::<usize>()
            <= MAX_COLUMNS
}

/// Whether a Markdown table is in `text`, told by the line under its header (`| --- | :-: |`).
fn has_table(text: &str) -> bool {
    text.lines().any(|line| {
        line.contains('|')
            && line.contains('-')
            && line
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | '>') || c.is_whitespace())
    })
}

/// Captain's answer before it has any words: how long it has worked. The face beside
/// it shows that it thinks ([`avatar::thinking`]).
fn placeholder(thinking: &Thinking, cx: &App) -> AnyElement {
    let muted = Tone::Muted.hsla(cx);
    let (variant, content) = surface(Who::Captain, cx);
    div()
        .id("captain-thinking")
        .test_support()
        .aria_label(t!("Quoll 在想", "Quoll is thinking"))
        .w_full()
        .flex()
        .flex_col()
        .child(
            Bubble::new()
                .alignment(MessageAlignment::Start)
                .with_variant(variant)
                .content(content)
                .max_w(relative(WIDEST))
                .child(
                    div()
                        .text_color(muted)
                        .child(SharedString::from(thinking.text.clone())),
                )
                .children(
                    thinking
                        .hint
                        .map(|h| div().text_xs().text_color(muted).truncate().child(h)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{fits_one_line, has_table};

    #[test]
    fn only_short_single_lines_shrink_their_bubble() {
        assert!(fits_one_line("Noted."));
        assert!(fits_one_line("好的，我去看一下。"));
        assert!(!fits_one_line("好的，我去看一下 worker 的结果再告诉你。"));
        assert!(!fits_one_line("one\ntwo"));
        assert!(!fits_one_line(&"word ".repeat(10)));
    }

    #[test]
    fn a_table_is_told_by_the_line_under_its_header() {
        assert!(has_table(
            "Done:\n\n| Task | State |\n| --- | :-: |\n| a | b |"
        ));
        assert!(has_table("a | b\n--- | ---\n1 | 2"));
        assert!(!has_table("a | b"));
        assert!(!has_table("one\n\n---\n\n- two"));
    }
}
