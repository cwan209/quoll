//! What an answer about one PR says of another whose order waits for its checks (`pr_green.rs`). "#333 的检查没过，照样合并吗？",
//! "改一下再合" says nothing of #301. "合吧，#301 等我看过再合" does.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::CaptainMessage;
use regex::Regex;

use super::pr::spoken;
use super::pr_second_look::{CLAUSE_ENDS, is_led_by_number};
use super::pr_told::told_rows;
use crate::domains::captain::pr_words::{is_of_others, is_plain_hold};

/// Only the ones asked about, the others not, or nothing at all for now.
static MORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:^|[^不])只[合并]|就(?:合|并)?[这那]一?个|\bonly (?:#|this|that|the)|\bjust (?:#|this|that)|",
        r"(?:另|别的|其[他它余]|剩).{0,12}(?:等|不|别|放|留|先|停|再说)|",
        r"\b(?:leave|keep|not|wait|hold)\b.{0,16}\b(?:others?|rest)\b|\b(?:others?|rest)\b.{0,16}\b(?:waits?|later|not|open|hold)\b|",
        r"(?:^|[，,。.！!\s])(?:先|都|全部?)?(?:停|暂停)|\b(?:stop|hold on|pause)\b|^\W*(?:(?:先|再)?等(?:一?下|等|会儿?|一?会儿?)|wait|hold)\W*$",
    ))
    .ok()
});
/// Said of one PR, it keeps it back.
static KEEPS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)等|不|别|先|再|放|留|还|没|停|明天|晚[上点]|稍后|回头|\b(?:no|not|waits?|leave|hold|later|after|until|tomorrow)\b",
    )
    .ok()
});
static NOTHING_WRONG: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)没(?:问题|事|意见)|不(?:错|变)|还是合|(?:等|\b(?:after|until)\b)?\s*(?:the|its|它的?)?\s*(?:检查|测试|ci|绿|checks?|tests?).*|no (?:problem|objections?)").ok()
});

fn has(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_none_or(|re| re.is_match(text))
}

/// "3 合，2 等 Rosa 看过": the number without a `#` was read only at the head of a message (exploratory TQ177, 12/30).
pub(super) fn holds_by_bare_number(text: &str, url: &str) -> bool {
    text.split(CLAUSE_ENDS).map(str::trim).any(|part| {
        let fine = NOTHING_WRONG.as_ref();
        let left = fine.map_or_else(|| part.into(), |re| re.replace_all(part, " "));
        is_led_by_number(part, url) && has(&KEEPS, &left)
    })
}

/// Whether an answer about others holds back those it was not asked about: "合吧，另外那个等我看过", "先停一下".
pub(super) fn holds_more_than_asked(answer: &str) -> bool {
    has(&MORE, answer)
}

/// Whether `m` answers a question of Quoll's that asks about other PRs only, and says no plain "don't merge" nor
/// anything of all. "#333 的检查没过，照样合并吗？", "改一下再合": it stopped #301 and #302 as well, which had
/// passed (real Claude, 12/30). Nor may it name this one: "合吧，#2 等我看过再合" let #2 be merged (exploratory TQ177, 12/30).
pub(super) fn answers_about_others(
    items: &[CaptainMessage],
    m: &CaptainMessage,
    url: &str,
) -> bool {
    let Some(at) = items.iter().position(|i| i.id == m.id) else {
        return false;
    };
    let words = m.body.to_lowercase();
    let of_all = [
        "都", "全", "所有", "一起", "all", "every", "them", "nothing",
    ];
    let numbers: BTreeSet<&str> = words.split(|c: char| !c.is_ascii_digit()).collect();
    let names_it = url.rsplit('/').next().is_some_and(|n| numbers.contains(n));
    if names_it || is_plain_hold(&m.body, url) || of_all.iter().any(|w| words.contains(w)) {
        return false;
    }
    let told = told_rows(items, at).into_iter().rev();
    let mut told = told.take_while(|t| !spoken(t, items));
    let asked = told.find(|t| t.body.contains(['?', '？']));
    asked.is_some_and(|q| is_of_others(&q.body, url))
}
