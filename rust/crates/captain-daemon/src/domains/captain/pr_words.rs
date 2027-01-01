//! What the words of a chat or a card name: a PR, by its number or its address, and whether they are about pushing
//! or about changing it. Whether the person ordered a merge is not read here: Quoll judges that (Luke, 12/31:
//! "留给claude判断").

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

pub use card::{about, offers_to_do};

pub use awaits::awaits_checks;
pub use names::{names, says_number, speaks_of};
pub use push_it::{forbids_push, says_open_pr, says_push, stops_push};
pub use push_yes::{asks_to_push, is_clear_yes, only_question};
pub use send_out::{is_about, keeps_in};
pub use to_mend::wants_a_change;
pub use twin::{is_of_a_twin, is_twin};
use usual::in_known_words;

mod awaits;
mod card;
mod names;
mod push_it;
mod push_yes;
mod ranges;
mod send_out;
mod to_mend;
mod twin;
mod usual;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Approve,
    Merge,
    Close,
    Comment,
    Label,
}

/// The patterns are constants, checked by the tests; one that did not compile would match nothing.
fn regex(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

static URL: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"https://([\w.-]+/[\w.-]+/[\w.-]+)/pull/(\d+)"));
static NUMBER: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)(?:([\w.-]+/[\w.-]+)#|#|\b(?:pr|pull request)\s*#?)(\d+)\b"));

fn all(re: &LazyLock<Option<Regex>>) -> Option<&Regex> {
    re.as_ref()
}

fn matches(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    // A pattern that is missing must not let anything through: it "matches" what forbids.
    all(re).is_none_or(|r| r.is_match(text))
}

impl Action {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Merge => "merge",
            Self::Close => "close",
            Self::Comment => "comment",
            Self::Label => "label",
        }
    }
}

/// The person's own lines: what they quote is somebody else's.
fn own_lines(text: &str) -> String {
    let own = text.lines().filter(|l| !l.trim_start().starts_with('>'));
    in_known_words(own.collect::<Vec<_>>().join("\n"))
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where `text` stands in `words`. Captain may begin it with a capital and end it with a full stop,
/// as a sentence on GitHub does (the first real run was refused for that).
fn find_text<'a>(words: &'a str, text: &str) -> Option<&'a str> {
    let text = squeezed(text);
    let text = text.trim_end_matches(['.', '。']);
    let first = text.chars().next()?;
    let rest = text.get(first.len_utf8()..)?;
    let found = |start: String| {
        let at = words.find(&format!("{start}{rest}"))?;
        words.get(at..at + start.len() + rest.len())
    };
    found(first.to_string()).or_else(|| found(first.to_lowercase().to_string()))
}

/// What a card shows, squeezed, as it stands and with the marks of its quotes taken off: Quoll puts a
/// comment on a card as a quote, and none of its lines was found (real Claude, 12/25).
fn shown(card: &str) -> [String; 2] {
    let lines = card.lines().map(|l| {
        let l = l.trim_start();
        l.strip_prefix('>').unwrap_or(l)
    });
    let unquoted = lines.collect::<Vec<_>>().join("\n");
    [squeezed(card), squeezed(&unquoted)]
}

/// The numbers of "#41", "PR 41" and "acme/site#41" in `text`.
fn prs_by_number(text: &str) -> BTreeSet<String> {
    let hits = all(&NUMBER).into_iter().flat_map(|r| r.captures_iter(text));
    hits.map(|c| c[2].to_owned()).collect()
}

/// Every PR address in `text`.
#[must_use]
pub fn urls(text: &str) -> BTreeSet<String> {
    let found = all(&URL).into_iter().flat_map(|r| r.find_iter(text));
    found.map(|m| m.as_str().to_owned()).collect()
}

/// `url` itself when it is the address of a PR and nothing more.
#[must_use]
pub fn is_pr(url: &str) -> bool {
    all(&URL)
        .and_then(|r| r.find(url))
        .is_some_and(|m| m.as_str() == url)
}

fn replaced(re: &LazyLock<Option<Regex>>, text: &str, with: &str) -> String {
    all(re).map_or_else(
        || text.to_owned(),
        |r| r.replace_all(text, with).into_owned(),
    )
}

fn without(re: &LazyLock<Option<Regex>>, text: &str) -> String {
    replaced(re, text, " ")
}
