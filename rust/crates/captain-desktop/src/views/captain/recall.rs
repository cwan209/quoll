//! 撤回: Esc takes back the person's newest message while Captain has not answered it. What Captain never
//! read goes away; when it had already started, it is stopped and the message stays with a note,
//! because it did read it.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, TestSupportExt as _, div};

use super::chat::{Line, Sent};
use crate::t;
use crate::ui::parts;
use crate::ui::tone::Tone;

#[derive(Debug, Clone, Copy)]
pub struct Recall {
    /// The message that can be taken back, by its place in the conversation.
    pub at: Option<usize>,
    pub busy: bool,
}

impl Recall {
    /// The note under message `i` when Captain was stopped on it.
    pub fn stopped(&self, i: usize, line: &Line, cx: &App) -> Option<AnyElement> {
        if line.sent != Sent::Stopped {
            return None;
        }
        // What it had written by then never reaches the history.
        let text = t!(
            "已停下；Quoll 读过这条，没写完的回答在「终端」里",
            "Stopped; Quoll had read this, its unfinished answer is under “Terminal”"
        );
        Some(
            h_flex()
                .w_full()
                .justify_end()
                .child(
                    div()
                        .id(SharedString::from(format!("captain-stopped-{i}")))
                        .test_support()
                        .aria_label(text)
                        .text_xs()
                        .text_color(Tone::Muted.hsla(cx))
                        .child(text),
                )
                .into_any_element(),
        )
    }

    /// Which key takes message `i` back, in the row under it, seen while the pointer is on `group`:
    /// there is no button (Luke 12/31), and nothing else says that Esc does it. A row of its own
    /// pushed the chat up and down as it came and went (Luke 12/29: "很突兀").
    pub fn hint(&self, i: usize, group: SharedString, cx: &App) -> Option<AnyElement> {
        if self.at != Some(i) {
            return None;
        }
        let text = if self.busy {
            t!("撤回中…", "Taking back…")
        } else {
            t!("Esc 撤回", "Esc to take back")
        };
        let hint = div()
            .id("captain-recall")
            .test_support()
            .aria_label(text)
            .text_xs()
            .text_color(Tone::Muted.hsla(cx))
            .child(text)
            .tooltip(parts::whole(t!(
                "Quoll 会停下，做过的事不撤销",
                "Quoll stops, what it already did stays"
            )));
        // Once Esc is pressed it stays, wherever the pointer is: the answer can take a while.
        let hint = if self.busy {
            hint
        } else {
            hint.opacity(0.).group_hover(group, |s| s.opacity(1.))
        };
        Some(hint.into_any_element())
    }
}

/// The text back in the box, in front of what the person typed since.
#[must_use]
pub fn back_in_box(text: &str, typed: &str) -> String {
    if typed.trim().is_empty() {
        text.to_owned()
    } else {
        let lines = text.contains('\n') || typed.contains('\n');
        let gap = if lines { '\n' } else { ' ' };
        format!("{text}{gap}{typed}")
    }
}

/// The same for a message that could not be sent: behind `earlier`, the ones that came back before
/// it. Two that waited for a daemon that hung stood in the box in reverse order (real Claude, 12/24).
/// Gives the box and how much of it is messages that were not sent.
#[must_use]
pub fn not_sent_in_box(text: &str, earlier: &str, typed: &str) -> (String, usize) {
    match typed.strip_prefix(earlier).filter(|_| !earlier.is_empty()) {
        Some(rest) => {
            let all = back_in_box(earlier, text);
            let len = all.len();
            let rest = rest.trim_start();
            (back_in_box(&all, rest), len)
        }
        None => (back_in_box(text, typed), text.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::{back_in_box, not_sent_in_box};

    #[test]
    fn messages_that_were_not_sent_keep_their_order() {
        let (one, len) = not_sent_in_box("一", "", "三");
        assert_eq!((one.as_str(), &one[..len]), ("一 三", "一"));
        let (two, len) = not_sent_in_box("二", &one[..len], &one);
        assert_eq!((two.as_str(), &two[..len]), ("一 二 三", "一 二"));
        // Changed since: nobody knows any more where the first one ends.
        assert_eq!(not_sent_in_box("二", "一", "壹").0, "二 壹");
    }

    #[test]
    fn what_was_typed_since_stays() {
        assert_eq!(back_in_box("改 README", ""), "改 README");
        assert_eq!(back_in_box("改 README", "标题"), "改 README 标题");
        assert_eq!(back_in_box("一\n二", "三"), "一\n二\n三");
        // A new task's words came back on the end of the line that was typed.
        assert_eq!(back_in_box("一", "二\n三"), "一\n二\n三");
    }
}
