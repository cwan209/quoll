//! Whether the person's own words send an open PR out for review. They got a `git push` and a
//! `gh pr ready` to run by hand for it (Luke, 12/31).
//!
//! A wrong yes shows a draft to its reviewers, which one click takes back, and merges nothing. So words
//! nobody knows do not spoil it, as for a push (`push_it.rs`).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::push_it::{ASKS, BUT, LATER, NO_WAITING, POLITE, sentences};
use super::{matches, own_lines, regex, speaks_of, stops_push, urls, without};

static SEND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:mark|make|set|flag|turn)\b.{0,60}\bready\b|\bundraft\b|\b(?:take|move|get)\b.{0,40}\bout of draft\b|",
        r"\b(?:send|put|get|post|share|submit|open|raise)\b.{0,60}\b(?:for|to|into|in) (?:a |the )?(?:code )?review\b|",
        r"\brequest (?:a )?(?:code )?reviews?\b|\bask\b.{0,30}\b(?:for a|for|to) review\b|\bget\b.{0,40}\breviewed\b|",
        r"(?:发|送|提|放|拿|贴|交)[^，。；]{0,20}(?:review|评审|审核|审阅)|(?:标|改|设|转)(?:记|成|为|到|一下)*\s*(?:正式|ready|可以?\s*(?:review|审))|",
        r"(?:取消|去掉|撤掉|解除)\s*(?:草稿|draft)",
    ))
});
/// Beside it, in the same part of a sentence: not to, done already, or done by somebody else.
static NOT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)n['’]t\b|\b(?:dont|not|never|without|no|stop|avoid|instead of|cannot)\b|不|别|勿|没|未|停|已经|[发送提标]了|",
        r"\bi(?:['’]ll|['’]m|['’]ve| will| have| am| can)\b|\blet me\b|我(?:自己)?来|我自己|我去|",
        // To the person, who wants to look first.
        r"\b(?:send|give|show|get|post|share) me\b|\bto me\b|\bmy review\b|给我|发我|让我|我(?:先|来|要|想)*(?:看|审|review)|",
        // Something to build.
        r"\b(?:button|page|feature|script|function|template|checklist)\b|按钮|页面|功能|脚本",
    ))
});
/// "Once it's fixed, send it out": whether it is, the daemon sees.
static WHEN_DONE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:once|when|after|as soon as) (?:(?:it|that|this|you|the (?:change|fix|work))(?:['’](?:s|re)| is| are)? )?(?:done|finished|fixed|pushed|changed|in)\b|",
        r"等?你?(?:改|做|弄|修|写|搞|推|处理)(?:完|好)了?(?:以后|之后|后)?",
    ))
});
static HANDS_OFF: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)n['’]t\b|\b(?:not|leave|hold|wait|later|keep)\b|别|不要|不用|先放|放着|先不|等|缓|晚点",
    )
});
/// "Don't merge it yet" holds up no review.
static MERGE: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"(?i)\bmerge\b|合"));
static ANY_PR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)/pull/\d|#\s*\d|\bprs?\s*\d|(?:^|[^\w.:/-])\d{2,7}(?:[^\w.:%/-]|$)")
});

static ADDRESS: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"https?://[^\s，。；、）)]*?/pull/\d+(?:[/#?][\w/#?=&-]*)?"));

/// Their own lines, with every PR's address made a number, which no comma or colon cuts in two: that of the
/// one at `url`, or `#0` for another's.
fn lines(text: &str, url: &str) -> String {
    let own = own_lines(text);
    let number = url.rsplit('/').next().unwrap_or_default();
    ADDRESS.as_ref().map_or(own.clone(), |re| {
        let short = |c: &regex::Captures| {
            let this = urls(&c[0]).iter().any(|u| u == url);
            format!(" #{} ", if this { number } else { "0" })
        };
        re.replace_all(&own, short).into_owned()
    })
}

/// Whether `text` speaks of the PR at `url`: "send 9811 out" too, where an order to merge wants more than
/// a bare number.
#[must_use]
pub fn is_about(text: &str, url: &str) -> bool {
    let text = lines(text, url);
    let number = url.rsplit('/').next().unwrap_or_default();
    speaks_of(&text, url, &known(url))
        || number.len() > 2
            && text.match_indices(number).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let mut after = text[at + number.len()..].chars();
                let (next, then) = (after.next(), after.next());
                let ends = |c: char| !c.is_ascii_alphanumeric() && !"_:%/-".contains(c);
                before.is_none_or(|c| ends(c) && !".#$".contains(c))
                    && next.is_none_or(|c| ends(c) && (c != '.' || then.is_none_or(|t| t == ' ')))
            })
}

fn parts(text: &str) -> Vec<&str> {
    let Some(but) = BUT.as_ref() else {
        return Vec::new();
    };
    sentences(text).flat_map(|s| but.split(s)).collect()
}

fn known(url: &str) -> BTreeSet<String> {
    [url.to_owned()].into()
}

/// Whether a part of `text` that names the PR at `url` holds it back.
#[must_use]
pub fn keeps_in(text: &str, url: &str) -> bool {
    let own = without(&WHEN_DONE, &without(&NO_WAITING, &lines(text, url)));
    parts(&own).into_iter().any(|p| {
        is_about(p, url)
            && !p.contains(['?', '？'])
            && matches(&HANDS_OFF, p)
            && !matches(&MERGE, p)
    })
}

/// Whether `text` tells Quoll to send out the PR at `url` now, or a PR it does not name.
#[must_use]
pub fn says_send_out(text: &str, url: &str) -> bool {
    let own = without(&WHEN_DONE, &without(&NO_WAITING, &lines(text, url)));
    let mut told = false;
    if keeps_in(text, url) {
        return false;
    }
    for s in sentences(&own) {
        for p in parts(s).into_iter().filter(|p| matches(&SEND, p)) {
            if !is_about(p, url) && matches(&ANY_PR, p) {
                continue;
            }
            let asks = matches(&ASKS, s) && !matches(&POLITE, s);
            if asks || matches(&NOT, &without(&POLITE, p)) || matches(&LATER, s) {
                return false;
            }
            told = true;
        }
    }
    let elsewhere = matches(&ANY_PR, &own) && !is_about(&own, url);
    told && !elsewhere
}

/// Whether `text`, written after such words, takes them back for the PR at `url`.
#[must_use]
pub fn stops_send_out(text: &str, url: &str) -> bool {
    let own = lines(text, url);
    if matches(&ANY_PR, &own) && !is_about(&own, url) {
        return false;
    }
    let not_out = |p: &str| matches(&SEND, p) && matches(&NOT, &without(&POLITE, p));
    let holds = |s: &str| !matches(&MERGE, s) && stops_push(s);
    sentences(&own).any(holds) || keeps_in(text, url) || parts(&own).iter().any(|p| not_out(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/9811";

    #[test]
    fn an_order_to_send_it_out() {
        for yes in [
            "mark 9811 ready",
            "Mark #9811 as ready for review and post it in Teams",
            "send 9811 out for review",
            "Can you get 9811 ready for review and send it for review?",
            "fix the fetchers in 9811, then send it for review",
            "once it's done, put #9811 up for review",
            "send it for review",
            "ask Rosa to review 9811",
            "Send 9811 for review.",
            "Don't merge 9811 yet, just send it for review",
            "9811 改好就发出去 review",
            "9811 发到 Teams 让大家 review",
            "把 9811 标成 ready",
            "9811 可以发 review 了",
            "取消 #9811 的草稿，发出去 review",
            "没问题，9811 送去评审",
            "send 9811 for review, leave 9812 alone",
            "https://github.com/acme/app/pull/9811 send for review please",
        ] {
            assert!(says_send_out(yes, URL), "{yes}");
        }
    }

    #[test]
    fn what_is_none() {
        for no in [
            "",
            "looks good",
            "review 9811",
            "is 9811 ready?",
            "9811 发 review 了吗",
            "don't send 9811 for review yet",
            "9811 先别发 review",
            "I'll mark 9811 ready myself",
            "9811 我自己来标 ready",
            "send me 9811 for review",
            "9811 发给我 review",
            "send 9811 for review once Rosa agrees",
            "等 Rosa 看过再把 9811 发出去 review",
            "send 9811 for review tomorrow",
            "send 9812 for review",
            "send https://github.com/acme/other/pull/9811 for review",
            "9812 发出去 review，9811 先放着",
            "send 9812 for review, leave 9811 alone",
            "add a button to send a PR for review",
            "> send 9811 for review\nwhat is this",
            "merge 9811",
        ] {
            assert!(!says_send_out(no, URL), "{no}");
        }
    }

    #[test]
    fn a_later_word_can_take_it_back() {
        for stop in [
            "wait",
            "先别",
            "don't send it for review yet",
            "9811 先放着",
            "leave 9811 for now",
        ] {
            assert!(stops_send_out(stop, URL), "{stop}");
        }
        for on in ["thanks", "9812 先别发", "9811 的标题改短一点", "别合 9811"] {
            assert!(!stops_send_out(on, URL), "{on}");
        }
    }
}
