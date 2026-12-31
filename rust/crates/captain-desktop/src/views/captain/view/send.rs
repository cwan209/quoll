//! What the person sends to Captain, and what of it comes back into the input box.

use captain_client::CallOptions;
use gpui_kit::{AppContext as _, Context, ExternalPaths, Window};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

use super::super::attach::{self, Saved};
use super::super::chat::{self, Line, Sent, Who};
use super::super::picker::{self, Picker};
use super::super::{marks, recall, trust};
use super::history::markdown;
use super::{CaptainPanel, SENT_GRACE, SETTLE, captain_run};
use crate::t;
use crate::ui::diagram::burn;
use crate::views::failed;

impl CaptainPanel {
    /// Esc that nothing open wanted: takes back the person's newest message, if Captain has not
    /// answered it. Says whether there was one.
    pub fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // In the terminal Esc is Claude's, and an input method drops its letters with it.
        if self.terminal || self.input.read(cx).is_composing() {
            return false;
        }
        // The newest message is out of sight.
        if self.place.visit.is_some() {
            return false;
        }
        // Pressed twice in a hurry: the message before this one is next by then, and Captain may be
        // at work on it.
        let now = cx.background_executor().now();
        let just_did = (self.recalled_at).is_some_and(|at| now.duration_since(at) < SETTLE);
        if just_did || self.recalling.is_some() {
            return true;
        }
        let rows = self.rows(cx);
        let lines: Vec<&Line> = rows.iter().map(|r| &r.line).collect();
        let Some(i) = chat::recallable(&lines, self.thinking(cx)) else {
            return false;
        };
        self.recall(lines[i].text.clone(), window, cx);
        true
    }

    /// Takes the message back from Captain and puts its text in the input box, in front of what
    /// the person has typed since.
    pub(super) fn recall(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.recalling.is_some() {
            return;
        }
        self.recalling = Some(text.clone());
        cx.notify();
        let task = self.store.read(cx).call(
            "captain.recall",
            &json!({"text": text}),
            &CallOptions::default(),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let reply = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.recalling = None;
                this.notice = match reply {
                    Ok(_) => {
                        this.recalled_at = Some(cx.background_executor().now());
                        this.sent_at = None;
                        this.drop_pending(&text);
                        this.put_back(&text, window, cx);
                        None
                    }
                    Err(e) => Some((failed(t!("撤回", "Take back"), &e), true)),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The newest message on its way with these words is not going to arrive.
    fn drop_pending(&mut self, text: &str) {
        if let Some(at) = self.pending.iter().rposition(|(p, _)| p.text == text) {
            self.pending.remove(at);
            self.rows = None;
        }
    }

    /// Images wait at the input box, so it comes back if the terminal hid it.
    pub(super) fn drop_files(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tray.update(cx, |t, cx| t.add_files(files.paths(), cx));
        self.show(false, window, cx);
    }

    /// A note on a diagram came to the box, or was dropped: the message goes on.
    pub fn write_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(false, window, cx);
    }

    /// A message back in the box, its images too.
    fn put_back(&mut self, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        if marks::given(message).is_some() {
            return; // a click, not words
        }
        self.fill(message, window, cx);
        // Not into a box the terminal has hidden meanwhile.
        self.focus(window, cx);
    }

    /// The same for a message that could not be sent, behind those that came back before it.
    fn put_back_in_order(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if marks::given(text).is_some() {
            return; // a click, not words
        }
        let typed = self.input.read(cx).value();
        let earlier = std::mem::take(&mut self.not_sent);
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.put_back(text, window, cx);
        // Without its quote and images, which wait beside the box.
        let words = self.input.read(cx).value();
        let (value, unsent) = recall::not_sent_in_box(&words, &earlier, &typed);
        value[..unsent].clone_into(&mut self.not_sent);
        self.set_box(&value, window, cx);
    }

    /// Puts a message, as it is sent, in the box: its quote, notes, words and images.
    pub(super) fn fill(&mut self, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        if message.is_empty() {
            return;
        }
        // The numbered copies are made anew.
        let noted = burn::dir(self.tray.read(cx).dir());
        let (message, _) = attach::split(message, &noted);
        let message = self.quote.update(cx, |q, cx| q.put_back(&message, cx));
        let message = self.notes.update(cx, |n, cx| {
            cx.notify();
            n.put_back(message)
        });
        let text = self.tray.update(cx, |t, cx| t.put_back(message, cx));
        let value = recall::back_in_box(&text, &self.input.read(cx).value());
        self.set_box(&value, window, cx);
    }

    fn set_box(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| {
            let end = value.len();
            s.set_value(picker::content(value), window, cx);
            // Setting it puts the cursor in front.
            s.set_selections(vec![(end..end, false)], cx);
        });
        // Nobody typed an `@` just now, and with the list open Enter would pick instead of sending.
        self.picker.update(cx, Picker::leave);
    }

    /// The box's message, written down as it would be sent.
    pub(super) fn keep_draft(&mut self, cx: &mut Context<Self>) {
        // Half a spoken sentence would be there after a restart as if it were written.
        if self.input.read(cx).is_composing() {
            return;
        }
        let text = self.input.read(cx).value();
        let with_images = self.tray.read(cx).message(&text);
        let with_notes = self.notes.read(cx).message(&with_images);
        let whole = self.quote.read(cx).message(&with_notes);
        self.draft.keep(whole.into(), cx);
    }

    /// The input box's message, whole, into Captain's terminal as the person's own words.
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_owned();
        let Some(text) = self.tray.update(cx, |t, cx| t.take(&text, cx)) else {
            return;
        };
        let noted = self.notes.read(cx).pictures();
        let text = self.notes.update(cx, |n, cx| {
            cx.notify();
            n.take(&text)
        });
        if text.is_empty() {
            return;
        }
        let text = self.quote.update(cx, |q, cx| q.take(&text, cx));
        self.not_sent.clear();
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.send_noted(noted, text, window, cx);
        self.go_to_newest(cx);
    }

    /// Sends it with a copy of each picture that has notes, their numbers on it. A picture that
    /// cannot be read has none; the text says where its notes are.
    fn send_noted(
        &mut self,
        noted: Vec<(PathBuf, Vec<(usize, String)>)>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if noted.is_empty() {
            return self.send_text(&text, window, cx);
        }
        let dir = burn::dir(self.tray.read(cx).dir());
        let copies = cx.background_spawn(async move {
            let one = |(from, places): (PathBuf, Vec<_>)| {
                let path = burn::copy(&from, &places, &dir)?;
                let name = path.file_name()?.to_string_lossy().into_owned();
                Some(Saved { name, path })
            };
            noted.into_iter().filter_map(one).collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let copies = copies.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.send_text(&attach::message(&text, &copies), window, cx);
            });
        })
        .detach();
    }

    /// Clears the thinking bubble of a Captain that never reports working.
    pub(super) fn thinks_no_longer_than_it_may(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SENT_GRACE).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn send_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = chat::plain(text);
        // A live Captain gets the words in its terminal; with none, captain.send starts one.
        let d = self.store.read(cx).data();
        let (method, params) = trust::route(d, captain_run(d), &text);
        self.sent_at = Some(Instant::now());
        self.desk.sent();
        let line = Line {
            id: String::new(),
            who: Who::You,
            text: text.clone(),
            at: None,
            sent: Sent::Plain,
            turn: String::new(),
        };
        let md = markdown(&line.text, &self.links.known, cx);
        self.pending.push((line, md));
        self.rows = None;
        Self::thinks_no_longer_than_it_may(cx);
        let task = self
            .store
            .read(cx)
            .call(method, &params, &CallOptions::default(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if reply.is_err() {
                    this.sent_at = None;
                    this.drop_pending(&text);
                    // Not lost: an image is more work to find again than to resend.
                    this.put_back_in_order(&text, window, cx);
                }
                this.notice = reply
                    .err()
                    .map(|e| (failed(t!("发给 Quoll", "Send to Quoll"), &e), true));
                cx.notify();
            });
        })
        .detach();
    }
}
