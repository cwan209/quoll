//! A handover whose commits are not on the task's branch (exploratory G3, 12/22). A verifier
//! passes such work, since the files are in the worktree, and then nothing lands.

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Verify;
use crate::domains::git::worktrees::OnBranch;

impl Verify {
    /// Puts the commits on the task's branch. When that takes a decision, what the agent has to do.
    pub(super) async fn off_branch(&self, task: &Task) -> Result<Option<String>, CaptainError> {
        let (OnBranch::Stray(why) | OnBranch::Elsewhere(why)) =
            self.worktrees.settle_branch(&task.id).await?
        else {
            return Ok(None);
        };
        Ok(Some(format!(
            "{why}. Only {} is delivered. Finish or abort what is under way, put this task's own work on that branch (nobody else's commits; nothing, if it changed nothing), and leave it checked out.",
            self.worktrees.branch_of(&task.id)
        )))
    }
}
