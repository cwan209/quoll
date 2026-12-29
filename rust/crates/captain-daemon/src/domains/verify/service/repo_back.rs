//! A check that could not run while the repository was away (its disk not mounted, its folder moved)
//! runs once it is there again, as the start of a task does (`scheduler/repo_back.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use captain_core::{AskListParams, AskState};

use super::Verify;
use super::not_checked::is_ours;
use crate::domains::git::worktrees::Worktrees;

/// What git says where the repository was, once only an empty folder is left there.
const EMPTY_PLACE: &str = "not a git repository";

/// A check that cannot run for another reason must not be tried for ever.
#[derive(Debug, Default)]
pub(super) struct Away {
    /// Cards whose repository was seen missing.
    cards: HashSet<String>,
    /// Tasks tried on the word of their card alone, once each: the repository can be back before
    /// anybody looks (CI, 12/29).
    tried: HashSet<String>,
}

impl Away {
    fn is_back(&mut self, card: &str, task: &str, says_so: bool) -> bool {
        self.cards.remove(card) || (says_so && self.tried.insert(task.to_owned()))
    }
}

impl Verify {
    pub(super) async fn check_with_repo(self: &Arc<Self>, away: &mut Away) {
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = self.store.query(|c| c.ask_all(&p)).unwrap_or_default();
        away.cards.retain(|id| open.iter().any(|a| a.id == *id));
        away.tried.retain(|t| {
            open.iter()
                .any(|a| is_ours(a) && a.task_id.as_ref() == Some(t))
        });
        for a in open.iter().filter(|a| is_ours(a)) {
            let Some(task) = a.task_id.as_deref() else {
                continue;
            };
            if !self.worktrees.repo_usable(task).await {
                away.cards.insert(a.id.clone());
                continue;
            }
            let says_so = Worktrees::is_about_the_repo(&a.body) || a.body.contains(EMPTY_PLACE);
            if away.is_back(&a.id, task, says_so)
                && let Err(e) = self.verify_or_tell(task, "its repository is there").await
            {
                tracing::warn!(task, error = %e, "the check still cannot run");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Away;

    #[test]
    fn a_card_is_believed_once_and_a_missing_repository_each_time() {
        let mut away = Away::default();
        assert!(!away.is_back("a_1", "t", false), "another reason");
        assert!(away.is_back("a_1", "t", true), "back before anybody looked");
        assert!(!away.is_back("a_2", "t", true), "it failed again");
        away.cards.insert("a_2".into());
        assert!(away.is_back("a_2", "t", true));
    }
}
