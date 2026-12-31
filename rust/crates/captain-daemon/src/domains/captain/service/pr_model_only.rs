//! A trial (Luke 12/31, on a card: "先测，过关再改"): with `CAPTAIN_MERGE_MODEL_ONLY=1` the patterns recognise no
//! order to merge in words the person typed. The small model reads each (`pr_second_look.rs`), and what
//! holds a merge up stays as it is. A click on one of a card's own choices needs no reading. Off by default.

use std::collections::BTreeSet;

use captain_core::Ask;

use super::Captain;
use super::pr::PrOrder;
use crate::domains::captain::pr_words::Action;

const NAME: &str = "CAPTAIN_MERGE_MODEL_ONLY";

/// The cards that they answered with one of its choices, as they stand before the words about the checks are
/// taken out of an answer (`pr_after.rs`).
pub(super) fn clicks(cards: &[Ask]) -> BTreeSet<String> {
    let is_choice = |a: &&Ask| {
        let answer = a.answer.as_deref().map(str::trim);
        a.options.iter().any(|o| Some(o.trim()) == answer)
    };
    cards
        .iter()
        .filter(is_choice)
        .map(|a| a.id.clone())
        .collect()
}

impl Captain {
    /// Whether the model reads the typed words in which the patterns found an order for `action`.
    pub(super) fn is_for_the_model(&self, action: Action) -> bool {
        self.rt.config.var(NAME) == Some("1") && action == Action::Merge
    }

    /// What the patterns say of `p`, beside what the model does with it: the two are compared after the day.
    pub(super) fn note_patterns(&self, p: &PrOrder, order: bool) {
        if self.is_for_the_model(p.action) {
            tracing::info!(
                url = p.url,
                words = p.words,
                order,
                "what the patterns say of a merge"
            );
        }
    }
}
