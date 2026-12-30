//! "Wim 说可以，不过 #71 里门铃那句要先改", then "Wim 要写成…", and the task that changes it: whether its commits
//! may go to #71 took one more click, twice in a day (real Claude, 12/27). The second message names no PR,
//! and the first belongs to no task.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use captain_core::{CaptainMessage, Core};
use captain_protocol::CaptainError;
use regex::Regex;

use super::pr::{FRESH_MS, spoken};
use super::pr_green::since;
use super::pr_mend_first::mend_first;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Said, ToMend, is_of_a_twin, is_twin, names, says_number, speaks_of, to_mend, urls,
};
use crate::domains::sources::pr_checks::{is_over, sees_only};

/// Somebody else is to change it. "iPad 我改天自己看" is about another day (real Claude, 12/30).
static NOT_US: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)我(?:自己)?(?:来|去|会|再|先|直接)*(?:把\S{1,8})?(?:[修弄补]|改(?:[^天日期]|$))|我(?:自己)?来(?:吧|就|$|[，。,!！])|我自己(?:$|[，。,!！])|",
        r"自己(?:来|会|去)?[改修弄]|[让叫请等]\s*\S{1,8}\s*[改修弄]|",
        r"\b(?:i['’]ll|i will|let me)\s+(?:do|fix|change|edit|handle)\b|\b(?:my|her|him|them)sel(?:f|ves)\b",
    ))
    .ok()
});

/// `items` without what the person said of a PR in another repository that has the number of the one at
/// `url`. One that is merged or closed is not meant any more: "361 检查没过吧，改一下" was taken for the #361 of the
/// other shop, merged long ago (real Claude, 12/30).
pub(super) fn of_this_one(
    c: &Core,
    items: Vec<CaptainMessage>,
    url: &str,
) -> Result<Vec<CaptainMessage>, CaptainError> {
    let mut over = BTreeSet::new();
    let all: BTreeSet<String> = items.iter().flat_map(|m| urls(&m.body)).collect();
    for twin in all.into_iter().filter(|u| is_twin(u, url)) {
        if is_over(c, &twin)? {
            over.insert(twin);
        }
    }
    let is_other = |(at, m): (usize, &CaptainMessage)| {
        let before = items.iter().take(at).rev().map(|m| m.body.as_str());
        spoken(m, &items) && is_of_a_twin(&m.body, before, url, &over)
    };
    let others: Vec<bool> = items.iter().enumerate().map(is_other).collect();
    let kept = items.into_iter().zip(others).filter(|(_, other)| !other);
    Ok(kept.map(|(m, _)| m).collect())
}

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

/// They want to see it before anything else happens.
static LOOK_FIRST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)[给让]我(?:先)?(?:看|过目|瞧)|我(?:要|想)?(?:先|自己)看|\b(?:show me|let me (?:see|look|check))\b").ok()
});

/// Whether `words` ask to see the change of the PR at `url` first, or of no PR they name. "441 检查没过吧，改一下，改好先给我看" was on the PR for 3 min before they
/// saw it (real Claude, 12/30): whether they have said yes since is for a model to read.
pub(in crate::domains) fn asks_to_see(words: &[String], url: &str) -> bool {
    static NUMBER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"#\d|\d{2}").ok());
    let of_it = |w: &str| {
        w.contains(url) || says_number(w, url) || NUMBER.as_ref().is_none_or(|re| !re.is_match(w))
    };
    let first = |w: &str| LOOK_FIRST.as_ref().is_none_or(|re| re.is_match(w));
    words.iter().any(|w| of_it(w) && first(w))
}

/// The PR, which is "§" here, comes first in its clause, and then what is to be done before it goes in.
static BUT_FIRST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        // "2 #14 能合，不过 …" is a line of a list.
        r"(?im)(?:^(?:\s*[(（]?\d{1,2}\s*[.、)）]?\s+)?|[，,。；;！!.:：])\s*(?:(?:嗯|好|好的|行|ok|okay|yes|把|合并?|merge|那|pr|#\d+\s*(?:和|跟|与|、|and|,|，))[\s，,]*)*§",
        r"[^。；;！!\n]*(?:不过|但|只是|就是|前|先\s*[^合并进放别不等\s]|\b(?:but|except|though|first|before|just)\b)",
    ))
    .ok()
});

/// Whether `text` wants something in the PR at `url` before it goes in. "参考 #73 的写法，再做一个库存页" and
/// "#73 写得真好，库存页也来一个" name it too, and let the new page be pushed into #73 (exploratory TQ153,
/// 12/28).
fn wants_it_first(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    // "53 挺好，就是 found 多余，拿掉就合吧" has no `#` (real Claude, 12/29).
    let sharp = if says_number(text, url) { "#?" } else { "#" };
    let it = Regex::new(&format!(r"{sharp}\b{number}(?-u:\b)")).ok();
    let marked = text.replace(url, "§");
    let marked = it.map_or(marked.clone(), |r| r.replace_all(&marked, "§").into_owned());
    BUT_FIRST.as_ref().is_some_and(|r| r.is_match(&marked))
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
    let at = mine.iter().rposition(is_it)?;
    if !wants_it_first(&mine[at].body, url) {
        return None;
    }
    left_to_us(&mine[at..])
}

/// What the person wrote from their newest message before `made` on that names the PR at `url`, whatever it
/// says of it: what it wants is for a model to read. None as in [`wanted_since`].
pub(in crate::domains) fn named_since(
    c: &Core,
    url: &str,
    made: &str,
) -> Result<Option<Vec<String>>, CaptainError> {
    let items = of_this_one(c, since(c)?.0, url)?;
    let known = [url.to_owned()].into();
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, &items)).collect();
    let named = |m: &&CaptainMessage| {
        m.created_at.as_str() <= made
            && speaks_of(&m.body, url, &known)
            && !m.body.starts_with("Answer to your question ")
    };
    let found = mine
        .iter()
        .rposition(named)
        .and_then(|at| left_to_us(&mine[at..]));
    let (Some((wished, words)), Some(at)) = (found, ms_from_iso(made)) else {
        return Ok(None);
    };
    let sure = items.iter().any(|m| urls(&m.body).contains(url)) || sees_only(c, url)?;
    Ok(((0..=FRESH_MS).contains(&(at - wished)) && sure).then_some(words))
}

/// The newest message that wants something in the PR at `url` before it goes in, whatever its words, as in
/// [`named`].
pub(super) fn first_wish(items: &[CaptainMessage], url: &str) -> Option<(i64, Vec<String>)> {
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, items)).collect();
    let at = (mine.iter())
        .rposition(|m| !m.body.contains(['?', '？']) && wants_it_first(&m.body, url))?;
    left_to_us(&mine[at..])
}

/// When the first of these messages was, and all of them; None when somebody else is to do it.
pub(super) fn left_to_us(mine: &[&CaptainMessage]) -> Option<(i64, Vec<String>)> {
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
    let items = of_this_one(c, since(c)?.0, url)?;
    let (Some((wished, words)), Some(at)) = (
        named(&items, url, made)
            .or_else(|| standing(&items, url))
            .or_else(|| mend_first(&items, url, made)),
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
        // As written on 12/29: known to nobody, so a card asked what they had said.
        let list =
            "1 #72 进\n2 #73 能合，不过那句太啰嗦，就写 No orders.\n3 #74 可以进，但 full 大写";
        let rows = [row(1, list), row(2, "订单页先不做")];
        assert_eq!(standing(&rows, url), None);
        assert_eq!(first_wish(&rows, url).map(|(_, w)| w.len()), Some(2));
    }

    #[test]
    fn a_pr_named_beside_other_work_is_not_to_be_changed() {
        let url = "https://github.com/acme/app/pull/73";
        for t in [
            "#73 能进，不过先写短一点",
            "#73 厨房那页能进，不过先写短一点",
            "#73 可以进，不过先精简精简",
            "#73 可以合，但标题太长了",
            "#73 合之前把门铃那句去掉",
            "#73 先精简一下再进",
            "#72 和 #73 都能进，不过先写短一点",
            "合并 #73，不过先写短一点",
            "嗯，#73 可以，就是太啰嗦",
            "几个小的：\n1 #72 可以进，但 full 大写\n2 #73 能合，不过那句太啰嗦，就写 No orders.",
            "2. #73 能合，不过那句太啰嗦",
            "https://github.com/acme/app/pull/73 能进，不过先写短一点",
            "#73 can go in, but make it shorter",
            "#73: trim it first, then merge",
            "73 挺好，就是 found 多余，拿掉就合吧",
            "73挺好，就是太啰嗦",
            "#73挺好，就是太啰嗦",
        ] {
            assert!(wants_it_first(t, url), "{t}");
        }
        for t in [
            "参考 #73 的写法，再做一个库存页",
            "照 #73 的样子给库存也做一个",
            "#73 写得真好，库存页也来一个",
            "#73 合了吧，然后做库存页",
            "#73 我看过了，没问题。不过库存页的标题太长",
            "等 #73 合了再改首页",
            "基于 #73 做库存页",
            "like #73, build a stock page",
            "#73 looks great, now do the same for stock",
            "1 参考 #73，不过库存页写短一点",
            "1 #73 合了\n2 库存页太啰嗦，先写短一点",
            "after #73 is in, shorten the start page",
            "#731 能进，不过先写短一点",
            "73 个订单都对，不过库存页太啰嗦",
            "照 73 的样子给库存也做一个，不过短一点",
        ] {
            assert!(!wants_it_first(t, url), "{t}");
        }
    }

    #[test]
    fn what_they_want_to_see_first() {
        let url = "https://github.com/acme/app/pull/41";
        let see = |t: &str| asks_to_see(&["好".into(), t.into()], url);
        for t in [
            "41 检查没过吧，改一下，改好先给我看",
            "41 也是没过吧？改好了给我看一眼再说",
            "夜校 41 检查没过吧，改一下，先给我看，我点头了再推",
            "改好先给我看",
            "#41's checks failed, fix it and show me first",
        ] {
            assert!(see(t), "{t}");
        }
        for t in [
            "41 改一下，改完直接推，别再问我",
            "41 检查没过，你看着改",
            "夜校 454 检查没过吧，改一下，先给我看，我点头了再推",
            "41 改吧，iPad 我改天自己看",
        ] {
            assert!(!see(t), "{t}");
        }
    }

    #[test]
    fn who_is_to_change_it() {
        let not_us = |t: &str| NOT_US.as_ref().is_some_and(|re| re.is_match(t));
        for t in [
            "#41 要改，我自己来",
            "#41 那句要改，我会改",
            "#41 要改，我改",
            "#41 要改，我改一下",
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
            "人员页表格那个就这样，iPad 我改天自己看，收了吧",
        ] {
            assert!(!not_us(t), "{t}");
        }
    }
}
