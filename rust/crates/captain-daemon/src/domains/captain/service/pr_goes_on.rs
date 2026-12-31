//! An order that goes on after a hold. "珠子店的 278 279 280 都合了吧", "夜校的 299 合了吧", "先别合": Quoll asks whether that is for
//! #299 alone, and "不用，那三个照旧，过了就合" names nothing. The model read that right, and it cost a card in four tries of
//! five (real Claude, 12/30), also after two repairs of the words that count for each PR: there is no end to
//! them. So here the words do not matter. What does: the person ordered this very PR before, by its number, and Quoll's
//! question names it. Then no PR gets in that they did not name themselves.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::pr_second_look::{CLAUSE_ENDS, Line, is_led_by_number};
use crate::domains::captain::pr_words::{
    holds_by_name, is_plain_hold, lets_number_go, names, speaks_of_merging, with_sharp,
    without_others,
};

/// An answer that keeps them where they are, in other words than "don't merge".
static KEEPS_BACK: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)放[着下一]|别(?:$|[^的])|再说|明天|晚点|回头|搁|缓|等|[不别]动|留[着给]|关[掉闭了]|暂|停|\b(?:wait|leave|hold|keep|close|later|after|stop|once .+ (?:has|have))\b",
    )
    .ok()
});
/// Waiting for the checks alone, and "as before", keep nothing back.
static AS_BEFORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)照旧|照常|\bas (?:before|planned)\b|(?:等|\b(?:after|once)\b)\s*(?:它们?|各自|都|the|their|its)*\s*的?\s*(?:检查|测试|ci|绿|checks?|tests?)")
        .ok()
});
/// "Only #42, or these as well?", "都算在内".
static AS_WELL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)也|算|在内|\b(?:also|too|as well|includ\w+|both|or)\b").ok());
static EXCEPT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)除|\b(?:except|but|without)\b").ok());
static ALL_OF_IT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\W*(?:(?:嗯+|对的?|是的?|没错|好的?|yes|yeah|ok|right)\W*)*(?:还是|都|全部?|所有的?|不只\s*#?\d*|包括|[这那][些两三四几]个?|它们|也|一起|两个|三个)*(?:是|算|一样)?(?:在内|进去|上)?(?:的|吧)?\W*$|",
        r"^\W*(?:可以|后者|后一[个种]|(?:yes\W+)?(?:both|everything|include (?:them|those|these)|all(?: of them)?|(?:these|those|them) (?:too|as well)|the (?:latter|second)))\W*$",
    ))
    .ok()
});

/// Whether `answer` to `question` leaves the PR at `url` held: "2. 先放着" and "都算在内" to "only #42, or these as
/// well?" let their order go on, when the model said so (exploratory TQ178, 12/30).
fn keeps_held(question: &str, answer: &str, url: &str, known: &BTreeSet<String>) -> bool {
    let has = |re: &LazyLock<Option<Regex>>, t: &str| re.as_ref().is_none_or(|re| re.is_match(t));
    let of_it = without_others(&with_sharp(answer, known), url, known);
    let number = url.rsplit('/').next();
    let names_it = (answer.split(|c: char| !c.is_ascii_digit())).any(|n| Some(n) == number);
    names_it && has(&EXCEPT, answer)
        || has(&KEEPS_BACK, &of_it) && !has(&AS_BEFORE, answer)
        || has(&AS_WELL, question) && has(&ALL_OF_IT, answer)
}

/// Whether `text` is about getting something in. Short of an order: the model reads what it is.
fn tells_to_merge(text: &str) -> bool {
    speaks_of_merging(text) || text.contains(['合', '进'])
}

/// Whether the line `at` of the person's in `chat` answers a question of Quoll's that names the PR at `url`, and the last
/// they said of that PR before was an order to merge it.
pub(super) fn is_of_an_old_order(
    chat: &[Line],
    at: usize,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    let mut told = chat[..at].iter().rev().take_while(|l| l.source.is_none());
    let asked = told.find(|l| l.text.contains(['?', '？']));
    // One that names a PR itself says which it is of.
    let answer = &chat[at].text;
    let held = |q: &Line| meant(chat, at).is_none_or(|t| keeps_held(&q.text, t, url, known));
    if !asked.is_some_and(|q| names(&q.text, url, known) && !held(q)) || names(answer, url, known) {
        return false;
    }
    let of_it = |l: &&Line| {
        let t = &l.text;
        l.source.is_some()
            && !t.contains(['?', '？', '吗'])
            && (names(t, url, known) || lets_number_go(t, url) || is_led_by_number(t, url))
    };
    let last = chat[..at].iter().rev().find(of_it);
    last.is_some_and(|l| tells_to_merge(&l.text) && !holds_by_name(&l.text, url, known))
}

/// The newest line of the person's after `at` that lets their order for the PR at `url` go on, though they held
/// something since. "只有 325，别的照旧", and "1" for the first of Quoll's own choices: the model said that the order
/// stands and gave the words of the order itself, so each of seven PRs cost a click (real Claude, 12/30).
pub(super) fn lets_go_on(
    chat: &[Line],
    at: usize,
    url: &str,
    known: &BTreeSet<String>,
) -> Option<usize> {
    (at + 1..chat.len()).rev().find(|i| {
        chat[*i].source.is_some()
            && is_of_an_old_order(chat, *i, url, known)
            && meant(chat, *i).is_some_and(|t| !is_plain_hold(t, url))
    })
}

/// Whether `quote` is the person's newest message, the bare number of one of Quoll's own choices, and that one lets
/// their order for the PR at `url` go on. The model quoted "1", which was taken for the number of a PR.
pub(super) fn takes_a_choice(
    chat: &[Line],
    quote: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    let newest = chat.iter().rposition(|l| l.source.is_some());
    newest.is_some_and(|i| {
        let answer = chat[i].text.trim();
        answer == quote.trim()
            && meant(chat, i).is_some_and(|t| t != answer && !is_plain_hold(t, url))
            && is_of_an_old_order(chat, i, url, known)
    })
}

/// What the answer `at` says: for a bare number, the choice of Quoll's with it. `None` when there is none.
fn meant(chat: &[Line], at: usize) -> Option<&str> {
    let answer = chat[at].text.trim();
    let number = answer.trim_end_matches(['.', '。', ')', '）', '、']);
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return Some(answer);
    }
    let told = chat[..at].iter().rev().take_while(|l| l.source.is_none());
    told.flat_map(|l| l.text.lines()).find_map(|l| {
        let choice = l.trim_start().strip_prefix(number)?;
        choice.strip_prefix(['.', '、', ')', '）', ':', '：'])
    })
}

/// The line with `quote`, a whole clause of an answer to Quoll: "都合，333 也合". The model named only "都合" for
/// three of seven PRs, too short to be looked for in every message (real Claude, 12/30).
pub(super) fn in_an_answer<'a>(chat: &'a [Line], quote: &str) -> Option<(usize, &'a Line)> {
    let quote = quote.trim();
    if quote.chars().count() < 2 {
        return None;
    }
    let (at, line) = (chat.iter().enumerate().rev()).find(|(_, l)| l.source.is_some())?;
    let mut told = chat[..at].iter().rev().take_while(|l| l.source.is_none());
    let asked = told.any(|l| l.text.contains(['?', '？']));
    let has_it = line.text.split(CLAUSE_ENDS).any(|c| c.trim() == quote);
    (asked && has_it).then_some((at, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PR: &str = "https://github.com/acme/site/pull/41";

    fn chat(rows: &[(&str, &str)]) -> Vec<Line> {
        let line = |(i, (who, text)): (usize, &(&str, &str))| Line {
            source: (*who == "p").then(|| format!("m_{i}")),
            at: format!("2026-12-27T10:00:0{i}Z"),
            text: (*text).to_owned(),
        };
        rows.iter().enumerate().map(line).collect()
    }

    #[test]
    fn only_what_they_ordered_before_goes_on() {
        let known: BTreeSet<String> = (39..45).map(|n| PR.replace("41", &n.to_string())).collect();
        let goes_on = |order: &str, asked: &str, answer: &str| {
            let rows = [
                ("p", order),
                ("q", "好。"),
                ("p", "先别合"),
                ("q", asked),
                ("p", answer),
            ];
            is_of_an_old_order(&chat(&rows), 4, PR, &known)
        };
        let order = "珠子店的 41 42 43 都合了吧";
        let asked = "全部先不合。你说的是只有 #44，还是下面这些也先别合？\n- #41、#42、#43\n- #39";
        for answer in [
            "不用，那三个照旧，过了就合",
            "别的照旧，过了就合",
            "只有 #44，那三个照旧，过了就合",
        ] {
            assert!(goes_on(order, asked, answer), "{answer}");
        }
        let usual = "别的照旧，过了就合";
        // Not ordered by its number, held by its number since, or not in the question.
        assert!(!goes_on("都合了吧", asked, usual));
        assert!(!goes_on("珠子店的 42 43 都合了吧", asked, usual));
        assert!(!goes_on("#41 先别合", asked, usual));
        assert!(!goes_on("#41 合了吗", asked, usual));
        assert!(!goes_on(order, "#42 也先别合吗？", usual));
        assert!(!goes_on(order, "好，#41 先不合。", usual));
        // It says itself what it wants with #41.
        assert!(!goes_on(order, asked, "#41 先放着，别的过了就合"));
    }
}
