//! A main task that passed its check and then only took in what was merged, below its parts. Four
//! PRs of a finished job were merged one after the other, and after each a verifier went over the
//! whole job again (real Claude, 12/31). Each part that had a conflict to solve is checked by
//! itself; what is left to ask of the whole is whether its tests still pass, and Quoll sees that.

use std::path::Path;

use captain_core::{Core, Task, TaskIntent, VerdictResult};
use captain_protocol::CaptainError;

use super::by_tests::Work;
use super::only_merged::still_holds;
use super::proven::{self, Again};
use super::whole::{newest, unseen};
use super::{TaskPlace, Verify};
use crate::domains::git::ship::recheck::pending;
use crate::domains::git::worktrees::Since;

/// The finished parts of `task`, on every level, whose newest check by a verifier passed.
fn passed_parts(c: &Core, task: &Task) -> Result<Vec<String>, CaptainError> {
    let nodes = c.task_nodes_around(&[&task.id])?;
    let mut out = Vec::new();
    let mut open = vec![task.id.as_str()];
    while let Some(above) = open.pop() {
        for n in nodes.values() {
            let t = &n.task;
            if t.parent_id.as_deref() != Some(above) || t.archived_at.is_some() {
                continue;
            }
            open.push(&t.id);
            let seen = c.verdict_list(&t.id)?;
            let passed = newest(&seen).is_some_and(|v| v.result == VerdictResult::Pass);
            if t.intent == TaskIntent::Done && passed {
                out.push(t.id.clone());
            }
        }
    }
    Ok(out)
}

impl Verify {
    /// Whether the check that `work`'s main task passed still speaks for it, once its tests pass.
    pub(super) async fn held(&self, work: &Work<'_>) -> Result<bool, CaptainError> {
        let (task, Some(own), TaskPlace::Git { repo, .. }) = (work.task, work.own, work.place)
        else {
            return Ok(false);
        };
        if task.parent_id.is_some() || task.intent == TaskIntent::Done {
            return Ok(false);
        }
        let parts = self.store.query(|c| {
            let holds = still_holds(c, &task.id)?.is_some()
                && !pending(c, &task.id)?
                && unseen(c, task)?.is_empty();
            if holds {
                passed_parts(c, task)
            } else {
                Ok(Vec::new())
            }
        })?;
        if parts.is_empty() {
            return Ok(false);
        }
        let repo = Path::new(repo);
        let Some(since) = self
            .worktrees
            .since_checked(repo, &task.id, &own.base)
            .await
        else {
            return Ok(false);
        };
        Ok(since.own.is_empty() && self.solved_in(repo, &since, &parts).await)
    }

    /// Whether every conflict solved by hand is in what a verifier passed of one of `parts`.
    async fn solved_in(&self, repo: &Path, since: &Since, parts: &[String]) -> bool {
        let mut by_hand: Vec<&str> = since
            .merges
            .iter()
            .filter(|(_, files)| !files.is_empty())
            .map(|(sha, _)| sha.as_str())
            .collect();
        for id in parts {
            if by_hand.is_empty() {
                break;
            }
            let Some(checked) = self.worktrees.checked_commit(repo, id).await else {
                continue;
            };
            let mut left = Vec::new();
            for sha in by_hand {
                if !self.worktrees.is_ancestor(repo, sha, &checked).await {
                    left.push(sha);
                }
            }
            by_hand = left;
        }
        by_hand.is_empty()
    }

    /// The tests of every part, on the files of the whole in `dir`: seen to pass there or in a part,
    /// or run now. One part's few tests do not speak for the others. `None`: one failed, or nobody
    /// saw any.
    pub(super) async fn tests_of_whole(
        &self,
        work: &Work<'_>,
        dir: &Path,
    ) -> Result<Option<String>, CaptainError> {
        let seen = self.proven.on(dir).await;
        if proven::tests_failed(&seen) {
            return Ok(None);
        }
        let ids = self.store.query(|c| passed_parts(c, work.task))?;
        let mut lines: Vec<Again> = Vec::new();
        let mut passed = Vec::new();
        for id in &ids {
            let Some(at) = self.store.query(|c| c.worktree_for_task(id))? else {
                continue;
            };
            let Some(there) = self.proven.tests_of(id) else {
                continue;
            };
            // The same place, in the worktree of the whole.
            let Ok(inside) = there.dir.strip_prefix(&at.path) else {
                continue;
            };
            let here = Again {
                line: there.line.clone(),
                dir: dir.join(inside),
            };
            if lines.contains(&here) {
                continue;
            }
            if proven::saw_pass(&seen, &there) || proven::saw_pass(&seen, &here) {
                passed.push(here.line.clone());
            } else {
                if !here.dir.is_dir() {
                    return Ok(None);
                }
                let Some(line) = self.run_tests(work, dir, here.clone()).await? else {
                    return Ok(None);
                };
                passed.push(line);
            }
            lines.push(here);
        }
        Ok((!passed.is_empty()).then(|| passed.join("`, `")))
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
