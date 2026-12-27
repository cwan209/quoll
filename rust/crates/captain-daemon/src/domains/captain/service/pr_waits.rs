//! An order that waits for somebody ("Judith 点头就合并 #74"), against what the person wrote later
//! (`pr_words/waits_for.rs`).

use captain_core::{Ask, CaptainMessage};

use super::pr::{FRESH_MS, PrOrder, row_of, spoken};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, Said, click_waits, counts_right, refusal, since_agreed, still_waits,
};

/// What the person typed themselves in the last hours, each with when, oldest first. The row of a click
/// has the question of its card in it.
pub(super) fn typed<'a>(
    items: &'a [CaptainMessage],
    cards: &[Ask],
    now_ms: i64,
) -> Vec<(&'a str, &'a str)> {
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= FRESH_MS);
    items
        .iter()
        .filter(|m| spoken(m, items) && fresh(&m.created_at))
        .filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))))
        .map(|m| (m.created_at.as_str(), m.body.as_str()))
        .collect()
}

/// `typed` without a yes that counts other PRs than those that waited for it.
fn without_miscounted<'a>(typed: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mine: Vec<&str> = typed.iter().map(|t| t.1).collect();
    let right = typed.iter().filter(|t| counts_right(t.1, &mine));
    right.copied().collect()
}

/// Whether the order in `said`, given at `at`, waited for somebody only, and the person told since then that
/// they agreed.
pub(super) fn is_free(said: &Said<'_>, at: &str, typed: &[(&str, &str)], p: &PrOrder) -> bool {
    let typed = without_miscounted(typed);
    let since: Vec<&str> = typed.iter().filter(|t| t.0 > at).map(|t| t.1).collect();
    let left = (p.action == Action::Merge)
        .then(|| since_agreed(said.words, &since, &p.url))
        .flatten();
    left.is_some_and(|words| {
        let said = Said {
            words: &words,
            ..said.clone()
        };
        refusal(&said, p.action, &p.url, p.text.as_deref()).is_none()
    })
}

/// Why the click on `card` has to wait for somebody still. The button may tell of the yes itself:
/// "Rosa 都看过了，合并 #1 和 #2".
pub(super) fn waits(
    card: &Ask,
    answer: &str,
    typed: &[(&str, &str)],
    p: &PrOrder,
) -> Option<String> {
    let typed = without_miscounted(typed);
    let told = answer.split(['，', ',']).next();
    let since = typed.iter().filter(|t| t.0 > card.created_at.as_str());
    let since: Vec<&str> = since.map(|t| t.1).chain(told).collect();
    let mine: Vec<&str> = typed.iter().map(|t| t.1).chain(told).collect();
    let who = (p.action == Action::Merge)
        .then(|| {
            click_waits(answer, &since, &p.url)
                .or_else(|| still_waits(&mine, (&card.body, &since), &p.url))
        })
        .flatten()?;
    Some(format!(
        "the person said to wait for {who}, and has not said that {who} agreed"
    ))
}
