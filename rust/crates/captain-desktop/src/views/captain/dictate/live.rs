//! The words in the box. While they are being said they are marked, as an input method marks what is
//! not final: underlined, replaced as a whole, and one step for ⌘Z in the end.

use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, EntityInputHandler as _, Window};

use super::{By, Dictation, words};
use crate::{t, tf};

/// What a running recording has put into the box.
pub struct Shown {
    text: String,
    /// What was selected there before.
    instead: String,
}

/// Where the next words go.
enum Place {
    /// Over the ones shown, or over what is selected.
    There,
    /// The person's own input method is at work.
    Taken,
    /// The person wrote over them.
    Gone,
}

impl Dictation {
    /// The words so far.
    pub(super) fn show(&mut self, text: &str, by: By, window: &mut Window, cx: &mut Context<Self>) {
        match place(&self.input, self.shown.as_ref(), window, cx) {
            Place::There => {}
            Place::Taken => return,
            // ⌥ was held to type a sign like å, not to speak.
            Place::Gone if by == By::Key => {
                self.shown = None;
                self.cancel(window, cx);
                return;
            }
            Place::Gone => self.shown = None,
        }
        let (text, over) = self.fitted(text, window, cx);
        self.input.update(cx, |s, cx| {
            s.replace_and_mark_text_in_range(None, &text, None, window, cx);
        });
        let instead = self.shown.take().map_or(over, |s| s.instead);
        self.shown = Some(Shown { text, instead });
    }

    /// The whole recording, heard once more from its beginning.
    pub(super) fn write(
        &mut self,
        text: &str,
        by: By,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            self.take_back(window, cx);
            let none = t!("没听到说话", "Heard nothing");
            self.note = Some((none.to_owned(), false));
            return;
        }
        place(&self.input, self.shown.as_ref(), window, cx);
        let (fitted, _) = self.fitted(text, window, cx);
        self.shown = None;
        self.input.update(cx, |s, cx| {
            if s.is_composing() {
                s.replace_text_in_range(None, &fitted, window, cx);
            } else {
                s.replace(fitted, window, cx);
            }
            if by == By::Button {
                s.focus(window, cx);
            }
        });
        let strange = words::strange_prs(text, &self.picker.read(cx).pr_numbers());
        if !strange.is_empty() {
            let numbers: Vec<String> = strange.iter().map(|n| format!("PR {n}")).collect();
            self.note = Some((
                tf!(
                    "Quoll 不知道 {}，看看号码听对没有",
                    "Quoll does not know {}: check the number",
                    numbers.join(t!("、", ", "))
                ),
                true,
            ));
        }
    }

    /// The box as it was before the recording.
    pub(super) fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let there = place(&self.input, self.shown.as_ref(), window, cx);
        let Some(shown) = self.shown.take() else {
            return;
        };
        if matches!(there, Place::There) {
            self.input.update(cx, |s, cx| {
                s.replace_text_in_range(None, &shown.instead, window, cx);
            });
        }
    }

    /// `text` with the spaces it needs where it goes, and what it goes over.
    fn fitted(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> (String, String) {
        self.input.update(cx, |s, cx| {
            let value = s.value();
            let marked = s.marked_text_range(window, cx);
            let at = marked.map_or_else(|| s.selected_range(), |r| bytes(&value, &r));
            let part = |r: std::ops::Range<usize>| value.get(r).unwrap_or_default().to_owned();
            let (before, over) = (part(0..at.start), part(at.clone()));
            let after = part(at.end..value.len());
            (words::between(&before, text, &after), over)
        })
    }
}

/// Finds the place, and selects the words there if the mark is gone: a click into the box ends it.
fn place(
    input: &Entity<TextareaState>,
    shown: Option<&Shown>,
    window: &mut Window,
    cx: &mut Context<Dictation>,
) -> Place {
    input.update(cx, |s, cx| {
        let value = s.value();
        let marked = s
            .marked_text_range(window, cx)
            .and_then(|r| value.get(bytes(&value, &r)).map(ToOwned::to_owned));
        let ours = shown.map(|s| s.text.as_str());
        if marked.is_some() {
            return if marked.as_deref() == ours {
                Place::There
            } else {
                Place::Taken
            };
        }
        let Some(ours) = ours else {
            return Place::There;
        };
        let Some(at) = value.find(ours) else {
            return Place::Gone;
        };
        s.set_selected_range(at..at + ours.len(), cx);
        Place::There
    })
}

/// A range in UTF-16, as macOS counts, in bytes.
fn bytes(text: &str, range: &std::ops::Range<usize>) -> std::ops::Range<usize> {
    let byte = |want: usize| {
        let mut units = 0;
        let mut chars = text.char_indices();
        chars
            .find(|(_, c)| {
                let here = units >= want;
                units += c.len_utf16();
                here
            })
            .map_or(text.len(), |(at, _)| at)
    };
    byte(range.start)..byte(range.end)
}

#[cfg(test)]
mod tests {
    use super::bytes;

    #[test]
    fn utf16_places_are_found_in_bytes() {
        assert_eq!(bytes("a中😀b", &(1..2)), 1..4);
        assert_eq!(bytes("a中😀b", &(2..4)), 4..8);
        assert_eq!(bytes("a中😀b", &(4..9)), 8..9);
    }
}
