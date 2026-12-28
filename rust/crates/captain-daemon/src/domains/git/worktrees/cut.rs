//! Where a task's branch starts.

use std::path::Path;

use captain_protocol::CaptainError;

use super::super::checkout_state::is_half_way;
use super::{EnsuredWorktree, Worktrees};

impl Worktrees {
    /// Where a new task branch starts: its parent's branch with finished siblings merged in, or
    /// where its own PR starts (`pr_units.rs`).
    pub(super) async fn cut_point(
        &self,
        repo: &str,
        task_id: &str,
    ) -> Result<String, CaptainError> {
        let task = self.task(task_id)?;
        if let Some(cut) = self.unit_cut(Path::new(repo), &task).await? {
            return Ok(cut);
        }
        let Some(parent_id) = task.parent_id.clone() else {
            return self.fresh_default_sha(Path::new(repo)).await;
        };
        let parent = self.ensure_made(&parent_id).await?;
        // The agent there, or the person, solves a merge: this one starts from what is committed, and
        // `work_not_here` names what it lacks. Refused, it was not started when that merge was done
        // either (exploratory TQ109, 12/25).
        let brought = async {
            self.integrate(&parent_id).await?;
            self.bring_waited(Path::new(repo), &task, &parent_id, Path::new(&parent.path))
                .await
        };
        match brought.await {
            Err(e) if is_half_way(&e.body.message) => {
                tracing::info!(task_id, parent_id, "starts beside an unfinished merge");
            }
            other => other?,
        }
        self.g(
            Path::new(repo),
            &["rev-parse", &format!("refs/heads/{}", parent.branch)],
        )
        .await
    }

    /// The parent's worktree for a branch to start from. It is set up beside that: with an install
    /// at every layer above it, the first agent of a tree started after all of them, one after the
    /// other (measured 12/28: 25 s for three of 8 s). Whoever works, merges or checks there waits.
    async fn ensure_made(&self, parent_id: &str) -> Result<EnsuredWorktree, CaptainError> {
        let made = Box::pin(self.make(parent_id)).await?;
        if self.is_set_up(Path::new(&made.path)) {
            return Ok(made);
        }
        if let Some(me) = self.me.upgrade() {
            let id = parent_id.to_owned();
            tokio::spawn(async move {
                if let Err(e) = me.ensure(&id).await {
                    tracing::warn!(task = id, error = %e, "a parent's worktree was not set up");
                }
            });
        }
        Ok(made)
    }
}
