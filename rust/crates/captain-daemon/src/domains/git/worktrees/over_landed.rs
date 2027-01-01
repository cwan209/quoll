//! Subtasks with a PR each, some of them merged by the person while the tree goes on. What was
//! solved on the way to the default branch is only there: the tree's branch still has the merged
//! ones as they were before, so an open one that has the default branch in it conflicted with those.
//! A card then asked which PR goes first, of two that had no conflict, and doing what it said
//! changed nothing (random walk, 12/30).

use std::path::Path;

use captain_core::domains::worktrees::WorktreeRecord;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::merge_subject::merge_of;
use super::pin::refs;
use super::restack::Restacked;
use crate::domains::git::ship::again::landed_whole;

impl Worktrees {
    /// Puts the default branch in place of the merged ones of `children` on the branch of `parent_id`, and
    /// the open ones on top, `child` with them. `false`: nothing changed, the open ones do conflict.
    pub(super) async fn over_landed(
        &self,
        parent_id: &str,
        child: &WorktreeRecord,
        children: &[WorktreeRecord],
    ) -> Result<bool, CaptainError> {
        if !self.is_pr_unit(&self.task(&child.task_id)?)? {
            return Ok(false);
        }
        let Some(parent) = self.record_of(parent_id)? else {
            return Ok(false);
        };
        let (repo, cwd) = (Path::new(&parent.repo), Path::new(&parent.path));
        let (mut open, mut landed) = (Vec::new(), false);
        for c in children {
            if !self.branch_exists(repo, &c.branch).await {
                continue;
            }
            let tip = format!("refs/heads/{}", c.branch);
            if landed_whole(self, repo, &c.branch, &tip).await {
                landed = true;
                continue;
            }
            open.push((c.branch.clone(), self.g(repo, &["rev-parse", &tip]).await?));
        }
        if !landed || !open.iter().any(|(b, _)| *b == child.branch) {
            return Ok(false);
        }
        let default = self.fresh_default_sha(repo).await?;
        // Only its subtasks' work can be put together again; what somebody committed there cannot.
        let own = [
            "rev-list",
            "--first-parent",
            "--no-merges",
            "--count",
            "HEAD",
            "--not",
            &default,
        ];
        if self.g(cwd, &own).await? != "0" {
            return Ok(false);
        }
        let Ok(whole) = self
            .joined(repo, &self.on_default(repo, open).await?)
            .await?
        else {
            return Ok(false);
        };
        let old = self.g(cwd, &["rev-parse", "HEAD"]).await?;
        let (tree, message) = (format!("{whole}^{{tree}}"), merge_of(&child.branch));
        let mut args = self.ident(repo).await;
        args.extend(
            [
                "commit-tree",
                &tree,
                "-p",
                &old,
                "-p",
                &whole,
                "-m",
                &message,
            ]
            .map(str::to_owned),
        );
        let new = self.g(repo, &refs(&args)).await?;
        let new = self.signed(repo, new).await;
        let full = format!("refs/heads/{}", parent.branch);
        let task = self.task(parent_id)?;
        let done = self.advance(repo, &task, &full, &old, &new).await?;
        tracing::info!(
            task = child.task_id,
            into = parent.branch,
            ?done,
            "put together again: some of its PRs are merged"
        );
        Ok(done == Restacked::Done)
    }
}
