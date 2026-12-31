//! Where agents work in a sandbox, the repository's pre-push hook does not run on what Quoll pushes
//! (`worktrees/pre_push.rs` says why). Real Claude, 12/23: nobody was told, three times out of three
//! (exploratory MR4).

use std::path::Path;

use super::ShipTrees;

/// Said with the delivery. Empty in a repository without such a hook.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SkippedHook(bool);

impl SkippedHook {
    /// After the PR's address in the task's history.
    pub fn in_history(&self) -> &'static str {
        if self.0 {
            " (the repository's pre-push hook did not run: with agents in a sandbox Quoll runs no hooks)"
        } else {
            ""
        }
    }

    /// At the end of the PR's text.
    pub fn in_pr(&self) -> &'static str {
        if self.0 {
            "\n\n_Pushed by Quoll, without the repository's `pre-push` hook._"
        } else {
            ""
        }
    }
}

impl ShipTrees {
    pub(super) async fn skipped_hook(&self, repo: &Path) -> SkippedHook {
        SkippedHook(self.worktrees.skips_hook(repo).await)
    }
}
