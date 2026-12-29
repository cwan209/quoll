//! A check that could not run while the repository was away (its disk not mounted, its folder moved)
//! runs once it is there again, as the start of a task does (`scheduler/repo_back.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use captain_core::{AskListParams, AskState};

use super::Verify;
use super::not_checked::is_ours;

impl Verify {
    /// `away` holds the cards for which the repository was seen missing: a check that cannot run
    /// for another reason must not be tried for ever.
    pub(super) async fn check_with_repo(self: &Arc<Self>, away: &mut HashSet<String>) {
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = self.store.query(|c| c.ask_all(&p)).unwrap_or_default();
        away.retain(|id| open.iter().any(|a| a.id == *id));
        for a in open.iter().filter(|a| is_ours(a)) {
            let Some(task) = a.task_id.as_deref() else {
                continue;
            };
            if !self.worktrees.repo_usable(task).await {
                away.insert(a.id.clone());
            } else if away.remove(&a.id)
                && let Err(e) = self.verify_or_tell(task, "its repository is there").await
            {
                tracing::warn!(task, error = %e, "the check still cannot run");
            }
        }
    }
}
