//! A PR its task's agent opened itself, from a branch of its own naming: a company's rules can ask
//! for one. Shipping knew a task's PR by the task's branch only, so once such a task was done nobody
//! was on the PR when it conflicted or its CI failed (Luke, 12/30). Its agent pushes that branch, as
//! it did before: Quoll does not know what else is on it.

use std::path::Path;

use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{Core, Task, TaskIntent};
use captain_protocol::{AskReason, CaptainError};
use serde_json::Value;

use super::ShipTrees;
use super::outgrown::{Case, NEEDS_YOU, Trouble};
use super::unanswered::{Back, is_over};
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::subscriptions::pr_links::{BY_ITS_AGENT, prs_in, task_of_branch};
use crate::domains::subscriptions::service::Observed;

/// Whether an agent of the task opened the PR `key` itself. The person's own PR, which a task's
/// commits went to, is on record just the same, and is theirs.
fn opened_it(c: &Core, task_id: &str, key: &str) -> Result<bool, CaptainError> {
    let past = c.task_past(task_id)?;
    Ok(past.iter().any(|i| {
        i.kind == "task.logged"
            && i.text.contains(BY_ITS_AGENT)
            && prs_in(&i.text).iter().any(|(k, _)| k == key)
    }))
}

/// The task that made the PR `key` on branch `head`: it is the task's branch, or its agent opened it.
pub fn task_of_pr(c: &Core, key: &str, head: Option<&str>) -> Result<Option<String>, CaptainError> {
    if let Some(head) = head
        && let Some(id) = task_of_branch(c, head)?
    {
        return Ok(Some(id));
    }
    let prs = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    for a in prs {
        if prs_in(&a.ref_).iter().any(|(k, _)| k == key) && opened_it(c, &a.task_id, key)? {
            return Ok(Some(a.task_id));
        }
    }
    Ok(None)
}

/// [`task_of_pr`] for a change of a PR.
pub(super) fn task_of_news(c: &Core, o: &Observed) -> Result<Option<String>, CaptainError> {
    task_of_pr(c, &o.item_key, head_of(o))
}

pub(super) fn head_of(o: &Observed) -> Option<&str> {
    o.change.data.get("headRef").and_then(Value::as_str)
}

/// What its agent does before and after the work itself.
pub(super) fn on_branch(remote: &str, branch: &str) -> (String, String) {
    (
        format!(
            "This PR goes out from the branch {branch}, not from the task's own. First, in the task's directory: `git fetch {remote} {branch}`, `git switch {branch}` and `git merge --ff-only {remote}/{branch}`. Do the work there: "
        ),
        format!(
            " Push it yourself with `git push {remote} {branch}`, never forced: Quoll does not push that branch. Then go back with `git switch -` and run `git merge --ff-only {branch}`; where git refuses that merge, leave it."
        ),
    )
}

impl ShipTrees {
    /// The branch `o`'s PR goes out from, when it is not the one of `task`.
    pub(super) fn other_branch<'a>(
        &self,
        task: &Task,
        o: &'a Observed,
    ) -> Result<Option<&'a str>, CaptainError> {
        let Some(head) = head_of(o) else {
            return Ok(None);
        };
        let of = self.store.query(|c| task_of_branch(c, head))?;
        Ok((of.as_deref() != Some(&task.id)).then_some(head))
    }

    /// The branch the PR goes into, as last polled; `None` when it is merged or closed.
    pub(super) async fn base_there(
        &self,
        repo: &Path,
        key: &str,
    ) -> Result<Option<String>, CaptainError> {
        let seen = self.store.query(|c| last_seen(c, key))?;
        Ok(match seen {
            Some(pr) if pr.state != "OPEN" => None,
            Some(pr) if !pr.base_ref.is_empty() => Some(pr.base_ref),
            _ => Some(self.worktrees.default_branch(repo).await),
        })
    }

    /// Trouble with a PR on another branch than the task's goes to the task's agent.
    pub(super) async fn mend_there(
        &self,
        task: &Task,
        (repo, branch): (&Path, &str),
        trouble: Trouble,
        o: &Observed,
    ) -> Result<(), CaptainError> {
        let Some(base) = self.base_there(repo, &o.item_key).await? else {
            return Ok(());
        };
        let tip = self.worktrees.fetch_branch(repo, branch).await?;
        let onto = self.worktrees.fetch_branch(repo, &base).await?;
        let solved = self.worktrees.is_ancestor(repo, &onto, &tip).await;
        let what = match trouble {
            // Resolved and pushed since GitHub looked.
            Trouble::Conflict if solved => return Ok(()),
            Trouble::Conflict => format!("it conflicts with {base}"),
            Trouble::Ci | Trouble::Review | Trouble::Report => trouble.said(o),
        };
        let case = Case {
            trouble,
            what,
            tip,
            base,
            o,
        };
        self.hand_back(task, repo, &case).await
    }

    /// Tells the person when the agent of `task` left such a PR as it was; `false` when `back` is not
    /// about one.
    pub(super) async fn unanswered_there(
        &self,
        task: &Task,
        back: &Back,
    ) -> Result<bool, CaptainError> {
        let own = self.worktrees.branch_of(&task.id);
        let there = self.store.query(|c| {
            for a in c.artifact_list(&ArtifactListParams {
                task_id: Some(task.id.clone()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })? {
                for (key, url) in prs_in(&a.ref_) {
                    let at_it = last_seen(c, &key)?
                        .is_some_and(|s| s.head_ref != own && s.head_sha.starts_with(&back.from));
                    if at_it && opened_it(c, &task.id, &key)? {
                        return Ok(Some(url));
                    }
                }
            }
            Ok::<_, CaptainError>(None)
        })?;
        let Some(url) = there else {
            return Ok(false);
        };
        let Some(now) = self.seen_now(&url).await? else {
            return Ok(true);
        };
        let moved = !now.head_sha.starts_with(&back.from);
        let task = self.store.query(|c| c.task_get(&task.id))?.task.task;
        if now.state == "OPEN"
            && !moved
            && !is_over(&back.kind, &now, &back.from)
            && task.intent == TaskIntent::Done
        {
            self.card(
                &task,
                &format!("{NEEDS_YOU}{}", back.changed_nothing(&url)),
                &[],
                AskReason::PrNeedsYou,
            )?;
        }
        Ok(true)
    }
}
