//! The card of a lookout: what it says, its buttons and its notification.

use serde_json::json;

use super::{switch, teach, when};
use crate::store::model::{About, Blind, Lookout, Sighting};
use crate::views::asks::card::{Act, Button, Send};
use crate::views::{Call, newtask};
use crate::{t, tf};

pub(super) fn blind_words(b: &Blind) -> String {
    let why = match b.why.as_str() {
        "sign_in" => t!("网页要重新登录。", "The page wants a sign-in. "),
        "not_read" => t!(
            "网页打开了，但是读不懂。",
            "The page opens, but cannot be read. "
        ),
        _ => t!("网页打不开。", "The page does not load. "),
    };
    let since = t!(
        "这之后出的事，我还不知道。",
        "What happened since then is unknown."
    );
    format!("{why}{since}")
}

/// `14:20 起看不见了`.
#[must_use]
pub fn blind_since(b: &Blind) -> String {
    tf!("{} 起看不见了", "Cannot see it since {}", when(&b.since))
}

/// The lines of a card in 等你处理; the whole finding is on the lookout's page.
#[must_use]
pub fn card_body(about: About<'_>) -> Vec<String> {
    match about {
        About::Blind(_, b) => vec![blind_since(b), blind_words(b)],
        About::Call(_, s) => {
            let mut out = vec![s.headline().to_owned()];
            match &s.triage {
                Some(t) => {
                    let because = t.cause.as_ref();
                    out.extend(because.map(|c| tf!("多半因为：{c}", "Most likely: {c}")));
                    let suggest = t.suggest.as_ref();
                    out.extend(suggest.map(|c| tf!("建议：{c}", "Suggested: {c}")));
                }
                None => out.push(s.why.clone()),
            }
            out
        }
    }
}

fn button(label: impl Into<String>, act: Act) -> Button {
    Button {
        label: label.into(),
        act,
    }
}

fn sends(label: &str, call: Call) -> Send {
    Send {
        label: label.to_owned(),
        call,
        after: None,
    }
}

/// The job a finding offers, as the person's own words to Quoll.
fn job(l: &Lookout, s: &Sighting) -> Option<(String, String)> {
    let job = s.triage.as_ref()?.job.as_ref()?;
    let url = s.url.as_deref().unwrap_or(&l.url);
    let words = tf!(
        "{}\n\n{}\n\n从「{}」看到的：{}（{url}）",
        "{}\n\n{}\n\nSeen by “{}”: {} ({url})",
        job.label,
        job.text,
        l.name,
        s.headline()
    );
    Some((job.label.clone(), newtask::message(&words, false)?))
}

/// The buttons of the card of ask `ask`, the main one first.
#[must_use]
pub fn card_buttons(ask: &str, about: About<'_>) -> Vec<Button> {
    let close = |label: &str| sends(label, Call::new("ask.dismiss", json!({"id": ask})));
    match about {
        About::Blind(l, b) => {
            let first = if b.why == "sign_in" {
                button(t!("去登录", "Sign in"), Act::SignIn(l.id.clone()))
            } else {
                let got = t!("知道了", "Got it");
                button(got, Act::Call(close(got)))
            };
            let off = t!("先关掉", "Turn it off");
            vec![
                first,
                button(off, Act::Call(sends(off, switch(&l.id, false)))),
            ]
        }
        About::Call(l, s) => {
            let mine = t!("我自己来", "I'll handle it");
            let mut out = Vec::new();
            if let Some((label, words)) = job(l, s) {
                let done = close(&label);
                out.push(button(label, Act::Hand { words, done }));
            }
            out.push(button(
                t!("看详情", "See details"),
                Act::OpenLookout(l.id.clone()),
            ));
            out.push(button(mine, Act::Call(close(mine))));
            if let Some((label, call)) = teach(s) {
                out.push(button(label, Act::Call(sends(label, call))));
            }
            out
        }
    }
}

/// The notification: its title and its line.
#[must_use]
pub fn note(about: About<'_>) -> (String, String) {
    let mut lines = card_body(about);
    let first = lines.remove(0);
    let (About::Call(l, _) | About::Blind(l, _)) = about;
    (tf!("{}：{first}", "{}: {first}", l.name), lines.join(" "))
}

#[cfg(test)]
#[path = "cards_tests.rs"]
mod tests;
