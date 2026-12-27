//! "Wim 说可以，不过 #71 里门铃那句要先改", then "Wim 要写成…", and the task that changes it: whether its commits
//! may go to #71 took one more click, twice in a day (real Claude, 12/27). The second message names no PR,
//! and the first belongs to no task.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use captain_core::Core;
use captain_protocol::CaptainError;
use regex::Regex;

use super::pr::{FRESH_MS, spoken};
use super::pr_green::since;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{Said, ToMend, to_mend, urls};
use crate::domains::sources::pr_checks::sees_only;

/// Somebody else is to change it.
static NOT_US: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)我(?:来|去|会|自己|再|先)|自己(?:来|会|去)?[改修弄]|[让叫请等]\s*\S{1,8}\s*[改修弄]|",
        r"\b(?:i['’]ll|i will|let me|myself|(?:her|him|them)sel(?:f|ves))\b",
    ))
    .ok()
});

/// What the person wrote from the message on in which they want the PR at `url` changed, when a task made
/// at `made` can be the answer to it. None when no such message stands.
pub(in crate::domains) fn wanted_since(
    c: &Core,
    url: &str,
    made: &str,
) -> Result<Option<Vec<String>>, CaptainError> {
    let (items, _) = since(c)?;
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, &items)).collect();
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
        return Ok(None);
    };
    let (Some(first), Some(made)) = (mine.get(at), ms_from_iso(made)) else {
        return Ok(None);
    };
    let wished = ms_from_iso(&first.created_at).unwrap_or(i64::MAX);
    let words: Vec<String> = mine.iter().skip(at).map(|m| m.body.clone()).collect();
    let not_us = NOT_US
        .as_ref()
        .is_none_or(|re| words.iter().any(|w| re.is_match(w)));
    // Another repository may have a PR of that number.
    let known = || {
        Ok::<_, CaptainError>(
            items.iter().any(|m| urls(&m.body).contains(url)) || sees_only(c, url)?,
        )
    };
    let answers_it = (0..=FRESH_MS).contains(&(made - wished));
    Ok((answers_it && !not_us && known()?).then_some(words))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "#41 needs work: the title is too long",
        ] {
            assert!(!not_us(t), "{t}");
        }
    }
}
