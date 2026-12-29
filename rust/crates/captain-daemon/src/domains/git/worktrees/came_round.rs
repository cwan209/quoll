//! A task's own work that came back to it. A subtask in another repository, or one with its own PR,
//! can wait for a part of this task while another part of this one waits for it. What this task took
//! in from there has its own part in it, and that part counted as the other's: the verifier and the
//! task's page did not show it (3 of 20 random plans in two repositories, 12/29).

use std::path::Path;

use captain_protocol::CaptainError;

use super::Worktrees;

impl Worktrees {
    /// `all` with what `sha`, a commit of another task, adds to it, without what `task_id` and its
    /// subtasks made themselves.
    pub(super) async fn with_theirs(
        &self,
        repo: &Path,
        task_id: &str,
        from: &str,
        all: String,
        sha: &str,
    ) -> Result<String, CaptainError> {
        if self.is_ancestor(repo, sha, &all).await {
            return Ok(all);
        }
        let Some(ours) = self.ours_inside(repo, task_id, from, sha).await? else {
            return Ok(self.with(repo, &all, sha).await.unwrap_or(all));
        };
        // Where the two cannot be told apart, both show: work nobody was shown is worse.
        let both = self
            .merged_commit(repo, &all, sha, Some(&ours), "base")
            .await?;
        Ok(both.unwrap_or(all))
    }

    /// What the subtasks of `task_id` made since `from` that `sha` has too.
    pub(super) async fn ours_inside(
        &self,
        repo: &Path,
        task_id: &str,
        from: &str,
        sha: &str,
    ) -> Result<Option<String>, CaptainError> {
        let mut ours: Vec<String> = Vec::new();
        let mut parents = vec![task_id.to_owned()];
        while let Some(parent) = parents.pop() {
            for w in self.store().query(|c| c.worktrees_below(&parent))? {
                let branch = format!("refs/heads/{}", w.branch);
                let shared = ["merge-base", "--all", &branch, sha];
                for b in self.raw(repo, &shared).await.stdout.lines() {
                    // Else it is the other's, merged there or gone on from.
                    if self.on_line(repo, from, &branch, b).await
                        && !self.on_line(repo, from, sha, b).await
                    {
                        ours.push(b.to_owned());
                    }
                }
                parents.push(w.task_id);
            }
        }
        Ok(self
            .one_with_all(repo, ours.iter().map(String::as_str))
            .await)
    }
}
