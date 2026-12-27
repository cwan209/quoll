//! The library by keyboard: ⌘F goes to the search box, Esc empties it, ↑ and ↓ open the row above
//! or below. A knowledge page is a view of its own, so the list's focus is kept here: with one per
//! view the second ↓ would reach nothing.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Div, Entity, FocusHandle, Focusable as _, Global, KeyDownEvent, MouseButton, ScrollHandle,
};

use super::Shelf;
use crate::app::nav::{self, Moved};

struct ListFocus(FocusHandle);

impl Global for ListFocus {}

fn list_focus(cx: &mut App) -> FocusHandle {
    if let Some(ListFocus(focus)) = cx.try_global() {
        return focus.clone();
    }
    let focus = cx.focus_handle();
    cx.set_global(ListFocus(focus.clone()));
    focus
}

/// The keys work on arrival, before anything there is clicked: the page left behind still had them,
/// and from one shelf to the next the switch has.
pub fn install(cx: &mut App) {
    let mut was = None;
    cx.subscribe(&nav::navigator(cx), move |_, Moved(route), cx| {
        let here = Shelf::of(route);
        if std::mem::replace(&mut was, here) != here && here.is_some() {
            let front = cx.active_window().or_else(|| cx.windows().first().copied());
            // Deferred: the click that led here is still being handled inside that window.
            cx.defer(move |cx| {
                let focus = list_focus(cx);
                let _ = front.map(|w| w.update(cx, |_, window, cx| window.focus(&focus, cx)));
            });
        }
    })
    .detach();
}

/// The rows as the keys see them: how many, which is open, and what opens one.
#[allow(missing_debug_implementations)] // holds a closure
pub struct Rows<F> {
    pub len: usize,
    pub open: Option<usize>,
    pub go: F,
}

pub fn keys<F: Fn(usize, &mut App) + 'static>(
    shelf: Div,
    search: &Entity<InputState>,
    scroll: &ScrollHandle,
    rows: Rows<F>,
    cx: &mut App,
) -> Div {
    let focus = list_focus(cx);
    let (list, search, scroll) = (focus.clone(), search.clone(), scroll.clone());
    shelf
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            // A click on plain text focuses nothing.
            if !focus.contains_focused(window, cx) {
                window.focus(&focus, cx);
            }
        })
        .on_key_down(move |ev: &KeyDownEvent, window, cx| {
            let key = &ev.keystroke;
            let typing = search.focus_handle(cx).contains_focused(window, cx);
            let plain = !key.modifiers.modified();
            match key.key.as_str() {
                "f" if key.modifiers.secondary(cx) && key.modifiers.number_of_modifiers() == 1 => {
                    search.update(cx, |s, cx| s.focus(window, cx));
                }
                "escape" if plain && typing => {
                    search.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        cx.emit(InputEvent::Change);
                    });
                    window.focus(&list, cx);
                }
                // Not in an editor on the right, whose arrows are its own.
                "up" | "down" if plain && (typing || list.is_focused(window)) => {
                    window.focus(&list, cx);
                    if let Some(to) = step(rows.open, rows.len, key.key == "down") {
                        scroll.scroll_to_item(to);
                        (rows.go)(to, cx);
                    }
                }
                _ => return,
            }
            cx.stop_propagation();
        })
}

/// The row to open next. The open one may not be among those found: then the first.
fn step(open: Option<usize>, len: usize, down: bool) -> Option<usize> {
    let to = match open {
        None => 0,
        Some(at) if down => at + 1,
        Some(at) => at.checked_sub(1)?,
    };
    (to < len).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn the_ends_of_the_list_stay_where_they_are() {
        assert_eq!(step(Some(0), 2, true), Some(1));
        assert_eq!(step(Some(1), 2, true), None);
        assert_eq!(step(Some(0), 2, false), None);
        assert_eq!(step(None, 2, false), Some(0));
        assert_eq!(step(None, 0, true), None);
    }
}
