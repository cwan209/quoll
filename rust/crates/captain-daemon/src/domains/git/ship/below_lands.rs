//! A subtask in another repository may build on the work of one that is not done yet: it waited for
//! a part of that one, and was cut from its branch. Where there are no PRs it lands by itself, and
//! the card said then that the default branch had been rewritten, with a command that would have
//! landed it without what it needs (random plans in two repositories, 12/29). It lands after the
//! other one instead, by itself.

use std::path::Path;
use std::time::{Duration, Instant};

use captain_core::Task;
use captain_core::domains::tasks::in_another_repo;
use captain_protocol::CaptainError;

use super::ShipTrees;
use crate::domains::git::cmd::git;

const EVERY: Duration = Duration::from_secs(5);

impl ShipTrees {
    /// Whether `task` holds work of one it waits for that is not on the default branch yet.
    pub(super) async fn waits_for_below(
        &self,
        task: &Task,
        repo: &Path,
    ) -> Result<bool, CaptainError> {
        if !in_another_repo(task) {
            return Ok(false);
        }
        let head = |branch: &str| format!("refs/heads/{branch}");
        let mine = head(&self.worktrees.branch_of(&task.id));
        let base = self.worktrees.default_branch(repo).await;
        for below in self.worktrees.stacked_on(repo, task).await? {
            // Put away: it never lands, so the person decides.
            if below.archived_at.is_some() {
                continue;
            }
            let theirs = head(&self.worktrees.branch_of(&below.id));
            if !self
                .shares_new_work(repo, &theirs, &mine, &head(&base))
                .await
            {
                continue;
            }
            if self.waits.plan_after(&task.id, Instant::now() + EVERY) {
                self.note(
                    &task.id,
                    format!(
                        "Builds on \"{}\", which is not on {base} yet: Quoll merges this one by itself once that is.",
                        below.title
                    ),
                )?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Both hold work that `base` lacks. Two that merged each other's parts share more than one last
    /// commit, and each of those counts.
    async fn shares_new_work(&self, repo: &Path, a: &str, b: &str, base: &str) -> bool {
        let opts = self.worktrees.git_options(repo);
        let last = Box::pin(git(repo, &["merge-base", "--all", a, b], &opts)).await;
        for sha in last.stdout.lines() {
            if !self.worktrees.is_ancestor(repo, sha, base).await {
                return true;
            }
        }
        false
    }
}
