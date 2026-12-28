//! "Wim 说可以，不过 #71 里门铃那句要先改", then "Wim 要写成…", and the task that changes it: whether its commits
//! may go to #71 took one more click, twice in a day (real Claude, 12/27). The second message names no PR,
//! and the first belongs to no task.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use captain_core::{CaptainMessage, Core};
use captain_protocol::CaptainError;
use regex::Regex;

use super::pr::{FRESH_MS, spoken};
use super::pr_green::since;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{Said, ToMend, names, to_mend, urls};
use crate::domains::sources::pr_checks::sees_only;

/// Somebody else is to change it.
static NOT_US: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)我(?:自己)?(?:来|去|会|再|先|直接)*(?:把\S{1,8})?[改修弄补]|我(?:自己)?来(?:吧|就|$|[，。,!！])|我自己(?:$|[，。,!！])|",
        r"自己(?:来|会|去)?[改修弄]|[让叫请等]\s*\S{1,8}\s*[改修弄]|",
        r"\b(?:i['’]ll|i will|let me)\s+(?:do|fix|change|edit|handle)\b|\b(?:my|her|him|them)sel(?:f|ves)\b",
    ))
    .ok()
});

/// The newest message in which the person wants the PR at `url` changed, when nothing they wrote since takes
/// that back or leaves it to somebody else: when it was, and all they wrote from there on.
pub(super) fn standing(items: &[CaptainMessage], url: &str) -> Option<(i64, Vec<String>)> {
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, items)).collect();
    // The row of a click has Quoll's question in it.
    let clicked = |b: &str| b.starts_with("Answer to your question ");
    let read = |b: &str| {
        if clicked(b) {
            String::new()
        } else {
            b.to_owned()
        }
    };
    let texts: Vec<String> = mine.iter().map(|m| read(&m.body)).collect();
    let said = Said {
        mine: texts.iter().map(String::as_str).collect(),
        open: [url.to_owned()].into(),
        titles: BTreeMap::new(),
        ..Said::default()
    };
    let Some(ToMend::Change(at)) = to_mend(&said, url) else {
        return None;
    };
    left_to_us(&mine[at..])
}

/// The newest message before `until` that names the PR at `url` and asks nothing, as in [`standing`]. "#73 厨房
/// 那页能进，不过先写短一点" has no word for a change that a pattern knows (2 of 2 cost a card, real Claude,
/// 12/28); that Quoll made a task of it says so.
fn named(items: &[CaptainMessage], url: &str, until: &str) -> Option<(i64, Vec<String>)> {
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, items)).collect();
    let known = [url.to_owned()].into();
    let is_it = |m: &&CaptainMessage| {
        m.created_at.as_str() <= until
            && !m.body.contains(['?', '？'])
            && names(&m.body, url, &known)
    };
    left_to_us(&mine[mine.iter().rposition(is_it)?..])
}

/// When the first of these messages was, and all of them; None when somebody else is to do it.
fn left_to_us(mine: &[&CaptainMessage]) -> Option<(i64, Vec<String>)> {
    let words: Vec<String> = mine.iter().map(|m| m.body.clone()).collect();
    let not_us = NOT_US
        .as_ref()
        .is_none_or(|re| words.iter().any(|w| re.is_match(w)));
    let wished = ms_from_iso(&mine.first()?.created_at)?;
    (!not_us).then_some((wished, words))
}

/// What the person wrote from the message on in which they want the PR at `url` changed, when a task made
/// at `made` can be the answer to it. None when no such message stands.
pub(in crate::domains) fn wanted_since(
    c: &Core,
    url: &str,
    made: &str,
) -> Result<Option<Vec<String>>, CaptainError> {
    let (items, _) = since(c)?;
    let (Some((wished, words)), Some(at)) = (
        named(&items, url, made).or_else(|| standing(&items, url)),
        ms_from_iso(made),
    ) else {
        return Ok(None);
    };
    // Another repository may have a PR of that number.
    let known = items.iter().any(|m| urls(&m.body).contains(url)) || sees_only(c, url)?;
    let answers_it = (0..=FRESH_MS).contains(&(at - wished));
    Ok((answers_it && known).then_some(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_no_pattern_knows_is_the_newest_message_that_names_the_pr() {
        let url = "https://github.com/acme/app/pull/73";
        let row = |i: usize, body: &str| CaptainMessage {
            id: format!("m_{i}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{i}"),
            kind: captain_core::CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin: captain_core::Origin::User,
            ok: None,
            created_at: format!("2026-12-28T04:0{i}:00.000Z"),
        };
        let made = "2026-12-28T04:05:00.000Z";
        let found = |all: &[&str]| {
            let rows: Vec<_> = all.iter().enumerate().map(|(i, b)| row(i, b)).collect();
            named(&rows, url, made).map(|(_, w)| w.len())
        };
        assert_eq!(found(&["#73 能进，不过先写短一点", "现在太啰嗦"]), Some(2));
        assert_eq!(found(&["#73 能进，不过先写短一点", "我来改"]), None);
        assert_eq!(found(&["#73 写的是什么？"]), None);
        assert_eq!(found(&["#74 先写短一点"]), None);
    }

    #[test]
    fn who_is_to_change_it() {
        let not_us = |t: &str| NOT_US.as_ref().is_some_and(|re| re.is_match(t));
        for t in [
            "#41 要改，我自己来",
            "#41 那句要改，我会改",
            "#41 要改，让 Nils 改",
            "#41 needs a fix, I'll do it",
        ] {
            assert!(not_us(t), "{t}");
        }
        for t in [
            "Wim 说可以，不过 #71 里门铃那句要先改",
            "Wim 要写成在办公室和楼下大厅都响",
            "行啊，绿了就合，我去开会了",
            "#41 needs work: the title is too long",
        ] {
            assert!(!not_us(t), "{t}");
        }
    }
}
