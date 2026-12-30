//! An order that goes on after a hold. "珠子店的 278 279 280 都合了吧", "夜校的 299 合了吧", "先别合": Quoll asks whether that is for
//! #299 alone, and "不用，那三个照旧，过了就合" names nothing. The model read that right, and it cost a card in four tries of
//! five (real Claude, 12/30), also after two repairs of the words that count for each PR: there is no end to
//! them. So here the words do not matter. What does: the person ordered this very PR before, by its number, and Quoll's
//! question names it. Then no PR gets in that they did not name themselves.

use std::collections::BTreeSet;

use super::pr_second_look::{Line, is_led_by_number};
use crate::domains::captain::pr_words::{holds_by_name, lets_number_go, names, speaks_of_merging};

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
    if !asked.is_some_and(|q| names(&q.text, url, known)) || names(answer, url, known) {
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
