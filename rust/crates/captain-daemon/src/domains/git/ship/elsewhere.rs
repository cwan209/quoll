//! Work that a PR of somebody else's branch has already. A task was to add to the person's own
//! PR, and they pushed its commit there themselves; its own branch then got a second PR with the same
//! work, which nobody had asked for (real Claude, 12/26).

use std::collections::BTreeSet;
use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;
use serde::Deserialize;

use super::again::Pr;
use super::{ShipTrees, gh_read};
use crate::domains::git::cmd::git;
use crate::domains::git::worktrees::is_task_branch;
use crate::domains::subscriptions::pr_links::{record_pr, task_of_branch};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Named {
    head_ref_name: String,
    #[serde(flatten)]
    pr: Pr,
}

/// The note on a task whose work is all in a PR that is not its own.
pub(super) fn none_of_its_own(branch: &str, url: &str, state: &str) -> String {
    let was = if state == "open" { "is" } else { "was" };
    format!("{branch} gets no PR of its own: all of its work {was} in {url}, which is {state}.")
}

impl ShipTrees {
    /// The PR that has everything `branch` has: an open one, or one that is merged into `base`. The
    /// person may merge theirs before the task is checked. It then got a second PR, and what waited
    /// for the merge waited for that one (black-box suite, 12/26). One of another task only when this one's
    /// commits were pushed there; the second value says so.
    pub(super) async fn stands_in(
        &self,
        task: &Task,
        repo_p: &Path,
        branch: &str,
        base: &str,
    ) -> Result<Option<(Pr, bool)>, CaptainError> {
        let opts = self.worktrees.git_options(repo_p);
        let tip = format!("refs/heads/{branch}");
        let tip = Box::pin(git(repo_p, &["rev-parse", "--verify", &tip], &opts)).await;
        if tip.code != 0 {
            return Ok(None);
        }
        let tip = tip.stdout.trim();
        // In this order, one that is merged between the two is in the second.
        for state in ["open", "merged"] {
            for Named { head_ref_name, pr } in self.others(repo_p, state).await? {
                let has = pr.head_ref_oid == tip || {
                    // Commits this repository has not fetched say nothing: then the PR is opened.
                    let args = ["merge-base", "--is-ancestor", tip, &pr.head_ref_oid];
                    Box::pin(git(repo_p, &args, &opts)).await.code == 0
                };
                let of_a_task = is_task_branch(&head_ref_name);
                if has
                    && (!of_a_task || self.went_onto(repo_p, task, tip, &head_ref_name).await?)
                    && (pr.state == "OPEN" || self.is_still_in(repo_p, base, &pr).await?)
                {
                    return Ok(Some((pr, of_a_task)));
                }
            }
        }
        Ok(None)
    }

    /// Whether `tip` of `task` came to be on `theirs`, the branch of another task, by a push. It got a PR of its
    /// own with the same work (2 of 2, real Claude, 12/31). A task stacked on this one has its commits too, and
    /// then this one's PR is still to come. The two differ in what this one has of the other: a push, never
    /// forced, needs all that was there.
    async fn went_onto(
        &self,
        repo: &Path,
        task: &Task,
        tip: &str,
        theirs: &str,
    ) -> Result<bool, CaptainError> {
        let Some(owner) = self.store.query(|c| task_of_branch(c, theirs))? else {
            return Ok(false);
        };
        if owner == task.id || self.is_stacked(&owner, &task.id)? {
            return Ok(false);
        }
        let Some(rec) = self.store.query(|c| c.worktree_for_task(&owner))? else {
            return Ok(false);
        };
        let default = self.worktrees.default_branch(repo).await;
        let main = self.worktrees.remote_ref(repo, &default).await;
        let full = format!("refs/heads/{theirs}");
        let own = ["rev-list", "--first-parent", "--no-merges", &full, "--not"];
        let args = [&own[..], &[&rec.base_sha, &main]].concat();
        let own = Box::pin(git(repo, &args, &self.worktrees.git_options(repo))).await;
        // Its oldest commit is the one that every push there has to have.
        let Some(first) = own.stdout.lines().last().filter(|_| own.code == 0) else {
            return Ok(false);
        };
        Ok(self.worktrees.is_ancestor(repo, first, tip).await)
    }

    /// Whether the task `upper`, or one it is a part of, waits for `lower`, also by others between them.
    fn is_stacked(&self, upper: &str, lower: &str) -> Result<bool, CaptainError> {
        let mut seen = BTreeSet::new();
        let mut next = vec![upper.to_owned()];
        while let Some(id) = next.pop() {
            if id == lower {
                return Ok(true);
            }
            if seen.insert(id.clone()) {
                let got = self.store.query(|c| c.task_get(&id))?;
                next.extend(got.blockers);
                next.extend(got.task.task.parent_id);
            }
        }
        Ok(false)
    }

    /// Whether the merged `pr` went into `base`, and nobody took it out again.
    async fn is_still_in(&self, repo_p: &Path, base: &str, pr: &Pr) -> Result<bool, CaptainError> {
        if pr.base_ref_name != base {
            return Ok(false);
        }
        // The merge may be newer than what this repository knows of it.
        self.worktrees.fetch_branch(repo_p, base).await?;
        Ok(matches!(self.taken_out(repo_p, base, pr).await, Ok(None)))
    }

    /// The newest PRs in `state`.
    async fn others(&self, repo_p: &Path, state: &str) -> Result<Vec<Named>, CaptainError> {
        let fields =
            "number,url,state,headRefName,headRefOid,baseRefName,mergeCommit,isCrossRepository";
        let args = [
            "pr", "list", "--state", state, "--json", fields, "--limit", "100",
        ];
        let Some(found) = gh_read::ask(&args, &self.gh(repo_p).await).await? else {
            return Ok(Vec::new());
        };
        Ok(serde_json::from_str(&found).unwrap_or_default())
    }

    /// Whether the person's PR at `url`, which the task's commits went to, was merged or closed with
    /// all of `branch` in it. It was merged half a minute before the task ended, and the task got a
    /// second PR with the same work (real Claude, 12/26).
    pub(super) async fn ended_with_it(
        &self,
        task: &Task,
        repo_p: &Path,
        branch: &str,
        url: &str,
    ) -> Result<bool, CaptainError> {
        let fields = "number,url,state,headRefOid,baseRefName,mergeCommit,isCrossRepository";
        let args = ["pr", "view", url, "--json", fields];
        let Some(found) = gh_read::ask(&args, &self.gh(repo_p).await).await? else {
            return Ok(false);
        };
        let Ok(pr) = serde_json::from_str::<Pr>(&found) else {
            tracing::warn!(url, "gh pr view answered something else");
            return Ok(false);
        };
        if pr.state == "OPEN" {
            return Ok(false);
        }
        self.fetch_head(repo_p, &pr).await;
        let tip = format!("refs/heads/{branch}");
        if !self
            .worktrees
            .is_ancestor(repo_p, &tip, &pr.head_ref_oid)
            .await
        {
            return Ok(false);
        }
        record_pr(&self.store, &task.id, url);
        self.note(
            &task.id,
            none_of_its_own(branch, url, &pr.state.to_lowercase()),
        )?;
        Ok(true)
    }
}
