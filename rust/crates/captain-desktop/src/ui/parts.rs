//! Small building blocks so pages look alike: buttons by importance, cards, list rows, the empty
//! state. (A task's status shape is line D's `views::status`.) Colours come from [`Tone`] only.
//!
//! Every button in `views/**` and `app/**` is made here (a test in `tests` below fails the build
//! otherwise), so how a button looks is decided in one place. Luke 12/21: buttons must not read as
//! text, and a button's shortcut shows when the pointer rests on it, not in its label. Luke 12/28:
//! too many words, too noisy. So what works on the page is an [`icon`], what belongs to one message
//! or row shows [`on_hover`], and words stay where a picture could be misread or a wrong press
//! costs something (merge, approve, stop, an answer). No outlines; only [`primary`] is filled.

use gpui_kit::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, ClickEvent, Div, ElementId, Hsla, KeyBinding, Keystroke, NoAction, SharedString,
    Stateful, Window, div, rems,
};

use super::glyph::Glyph;
use super::tone::Tone;
use crate::t;

/// The key context of every button here, for [`enter_presses`].
const BUTTON: &str = "PartsButton";

fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id).key_context(BUTTON)
}

/// Enter presses the button that has the focus ring, in a dialog too. A dialog takes Enter for
/// itself wherever the focus is: with the ring on 取消 it kept the report, with it on 复制命令 it
/// closed and copied nothing (exploratory test 12/23). Call after `gpui_kit::init`.
pub fn enter_presses(cx: &mut App) {
    let inside = format!("Dialog > {BUTTON}");
    cx.bind_keys([KeyBinding::new("enter", NoAction {}, Some(&inside))]);
}

/// `f` for the first press of a double click only. The second half lands on what the first one put
/// under the pointer: it deleted the next lesson unread, restored the next task and answered a
/// "delete for good?" (exploratory round 125, 12/25).
pub fn once(
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |ev, window, cx| {
        if ev.click_count() < 2 {
            f(ev, window, cx);
        }
    }
}

/// The one main action of an area (批准并开始, 发送): filled.
pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    button(id).primary().label(label)
}

/// Every other action in words: a soft grey face, on the background and on a card alike.
/// Built on gpui-kit's custom variant so disabled, hover and pressed still look like they should.
pub fn secondary(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    tinted(id, cx).label(label)
}

/// The other choices beside a [`primary`] one: a fainter face and grey words, so that the main one
/// stands out (Luke 12/22: a card with four equal buttons was noise).
pub fn lesser(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let text = Tone::Text.hsla(cx);
    let face = ButtonCustomVariant::new(cx)
        .color(text.opacity(0.24))
        .foreground(text.opacity(0.75))
        .hover(text.opacity(0.16))
        .active(text.opacity(0.24));
    button(id).custom(face).label(label)
}

/// No face until pointed at: for what stands in a bar or a row and is known by its shape or place.
fn bare(id: impl Into<ElementId>, cx: &App) -> Button {
    let text = Tone::Text.hsla(cx);
    let face = ButtonCustomVariant::new(cx)
        .foreground(text.opacity(0.62))
        .hover_foreground(text)
        .hover(text.opacity(0.12))
        .active(text.opacity(0.2));
    button(id).custom(face)
}

/// An action as a picture. `name` is what a screen reader says and what the tooltip shows; a
/// `tooltip` set after this replaces only the latter.
pub fn icon(
    id: impl Into<ElementId>,
    glyph: Glyph,
    name: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let name = name.into();
    icon_for_keys(id, glyph, name.clone(), cx).tooltip(name)
}

/// [`icon`] without a tooltip of its own, for [`with_keys`], which has one: two would show.
pub fn icon_for_keys(
    id: impl Into<ElementId>,
    glyph: Glyph,
    name: impl Into<SharedString>,
    cx: &App,
) -> Button {
    bare(id, cx).icon(glyph.icon()).accessibility_label(name)
}

/// A page of the app as a picture, `on` while it is open. Its name shows as soon as the pointer is
/// there: a place to go to is looked for, where an action's tooltip only explains. `count` is what
/// waits there. The button has `id`; what is given back is the box around it.
pub fn page_icon(
    id: &'static str,
    glyph: Glyph,
    name: impl Into<SharedString>,
    count: usize,
    on: bool,
    cx: &App,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let mut name: SharedString = name.into();
    if count > 0 {
        name = format!("{name} {count}").into();
    }
    let button = if on { tinted(id, cx) } else { bare(id, cx) };
    let button = button
        .icon(glyph.icon())
        .when(count > 0, |b| b.label(count.to_string()))
        .accessibility_label(name.clone())
        .aria_selected(on)
        .w_full()
        .on_click(open);
    div()
        .id(SharedString::from(format!("{id}-named")))
        .child(button)
        .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
        .tooltip_show_delay(std::time::Duration::ZERO)
}

/// Seen while the pointer is on `group` (the message or the row it belongs to), and when the
/// keyboard gets to it: one on every row at once is a wall of buttons. It keeps its place, so
/// nothing moves under the pointer.
pub fn on_hover(button: Button, group: impl Into<SharedString>) -> Button {
    button
        .opacity(0.)
        .group_hover(group.into(), |s| s.opacity(1.))
        .focus_visible(|s| s.opacity(1.))
}

fn tinted(id: impl Into<ElementId>, cx: &App) -> Button {
    let text = Tone::Text.hsla(cx);
    // gpui-kit fills with a fifth of this at rest, and with the other two as given.
    let face = ButtonCustomVariant::new(cx)
        .color(text.opacity(0.34))
        .foreground(text)
        // Hover has to read on video and at a glance, not only to the pixel (Mac mini 12/21).
        .hover(text.opacity(0.22))
        .active(text.opacity(0.32));
    button(id).custom(face)
}

/// [`secondary`] for a label that may be a whole sentence: it wraps and grows, where a button's own
/// label stays on one line and ran out of the card (exploratory test 12/22).
/// `main` fills it as [`primary`] is.
pub fn wrapping(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    main: bool,
    cx: &App,
) -> Button {
    let label = label.into();
    let button = if main {
        button(id).primary()
    } else {
        tinted(id, cx)
    };
    button
        .accessibility_label(label.clone())
        .w_full()
        .h_auto()
        .py_1()
        .child(div().w_full().min_w_0().whitespace_normal().child(label))
}

/// One option of a row of them (model, repo, a connector's roles): a face for the chosen one only.
/// Never white, which is for the page's main action. For one that stands alone, use [`toggle`]:
/// with no row around it, bare words do not read as a button.
pub fn choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Button {
    let b = if on { tinted(id, cx) } else { bare(id, cx) };
    b.label(label).aria_selected(on)
}

/// A switch on its own (评论, 选这个): a face either way, a stronger one while on.
pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Button {
    let text = Tone::Text.hsla(cx);
    let held = ButtonCustomVariant::new(cx)
        .color(text)
        .foreground(text)
        .hover(text.opacity(0.28))
        .active(text.opacity(0.36));
    let b = tinted(id, cx).label(label).aria_selected(on);
    if on { b.custom(held) } else { b }
}

/// A few views of the same thing in one strip (时间线 / 时长 / 花费), the pill sliding to the chosen
/// one. For picking a value to keep, use [`choice`].
pub fn segmented<L: Into<SharedString>>(
    id: impl Into<ElementId>,
    labels: impl IntoIterator<Item = L>,
    chosen: usize,
    on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> TabBar {
    TabBar::new(id)
        .segmented()
        .small()
        .children(labels.into_iter().map(|l| Tab::new().label(l)))
        .selected_index(chosen)
        .on_click(move |i, window, cx| on_change(*i, window, cx))
}

/// A page's outcome line. A failure stays until something replaces it, so it gets a ✕ (Luke
/// 12/22: one sat in the sidebar with no way to close it); a success fades by itself and has none.
pub fn closable(
    id: &'static str,
    line: impl IntoElement,
    failed: bool,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    h_flex()
        .w_full()
        .items_start()
        .gap_1()
        .child(div().flex_1().min_w_0().child(line))
        .when(failed, |d| {
            d.child(dismiss(SharedString::from(format!("{id}-close")), cx).on_click(on_close))
        })
}

/// The ✕ that puts away a line of news.
pub fn dismiss(id: impl Into<ElementId>, cx: &App) -> Button {
    icon(id, Glyph::Close, t!("关掉这条提示", "Dismiss"), cx)
        .xsmall()
        .flex_none()
}

/// Not an action but a place: a tab or a breadcrumb, where the row itself says "click me". Never
/// for something that does a thing; that is [`secondary`].
pub fn quiet(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    button(id).ghost().label(label)
}

/// A key cap for [`with_keys`]: a GPUI keystroke such as `"cmd-n"` shows as the platform writes it
/// (⌘N); anything else (`"A"`, `"A A"`) shows as it is.
#[must_use]
pub fn key(stroke: &'static str) -> Kbd {
    match Keystroke::parse(stroke) {
        Ok(k) if stroke.contains('-') => Kbd::new(k),
        _ => Kbd::label(stroke),
    }
}

/// `button`, with a tooltip saying what it does and its shortcut while the pointer rests on it.
/// `id` names the wrapper; tests and scripts still click the button by its own id.
pub fn with_keys(
    id: impl Into<ElementId>,
    button: Button,
    tip: impl Into<SharedString>,
    keys: Kbd,
) -> Stateful<Div> {
    let tip = tip.into();
    div()
        .id(id)
        .flex_none()
        .child(button)
        .tooltip(move |window, cx| {
            Tooltip::new(tip.clone())
                .key_binding(Some(keys.clone()))
                .build(window, cx)
        })
}

/// The tooltip of a line that may be cut short: all of it.
pub fn whole(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let text = text.clone();
        Tooltip::element(move |_, _| {
            // A long line ran out of the window.
            let all = div().id("whole-text").test_support().max_w(rems(40.));
            all.child(text.clone())
        })
        .build(window, cx)
    }
}

/// The fill of Captain's chat bubbles: as the task page's cards. Fainter than [`card`], so that the
/// boxes of a diagram still show on it.
pub fn card_ground(cx: &App) -> Hsla {
    let card = Tone::Surface.hsla(cx).opacity(0.6);
    Tone::Background.hsla(cx).blend(card)
}

/// A bordered block on the surface colour.
pub fn card(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(Tone::Border.hsla(cx))
        .bg(Tone::Surface.hsla(cx))
}

/// A clickable row in a list; `selected` greys it (never a status colour).
pub fn row(id: impl Into<ElementId>, selected: bool, cx: &App) -> Stateful<Div> {
    let hover = Tone::Selected.hsla(cx);
    h_flex()
        .id(id)
        .w_full()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .when(selected, move |r| r.bg(hover))
        .hover(move |r| r.bg(hover))
}

/// What an empty page or list says: what will be here, and how to get some.
pub fn empty(title: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_1()
        .child(div().text_color(Tone::Text.hsla(cx)).child(title.into()))
        .child(
            div()
                .text_sm()
                .text_color(Tone::Muted.hsla(cx))
                .child(hint.into()),
        )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    #[test]
    fn pages_make_buttons_through_parts_only() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src.join("views"), &mut files);
        rust_files(&src.join("app"), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(&src)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            if rel.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if code.contains("Button::new(") {
                    bad.push(format!("{rel}:{}", i + 1));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "make buttons with ui::parts::{{primary, secondary, quiet}} so they look alike:\n{}",
            bad.join("\n")
        );
    }
}
