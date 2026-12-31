//! Whether the person's own words are about a PR, and keep it back. Quoll reads this only for what it sends
//! by itself: a command that an agent runs is not held against their words (Luke, 12/31).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::push_it::{BUT, NO_WAITING, sentences};
use super::{matches, own_lines, regex, speaks_of, urls, without};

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

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/9811";

    #[test]
    fn what_keeps_this_one_back() {
        for held in [
            "9811 先放着",
            "leave 9811 for now",
            "9812 发出去 review，9811 先放着",
            "don't send 9811 for review yet",
        ] {
            assert!(keeps_in(held, URL), "{held}");
        }
        for goes in [
            "",
            "send 9811 for review, leave 9812 alone",
            "send https://github.com/acme/other/pull/9811 later",
            "别合 9811",
            "is 9811 ready?",
            "> leave 9811 alone\nwhat is this",
        ] {
            assert!(!keeps_in(goes, URL), "{goes}");
        }
    }

    #[test]
    fn a_bare_number_is_the_pr_too() {
        assert!(is_about("send 9811 out", URL) && is_about("Send 9811.", URL));
        assert!(!is_about("port 98110 and 1.9811", URL));
    }
}
