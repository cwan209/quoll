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

/// With more lines of tests than this a verifier is as quick.
const MANY: usize = 12;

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

/// The parts of `task`, on every level, and whether each has parts itself. `None`: one is not done.
fn finished_parts(c: &Core, task: &Task) -> Result<Option<Vec<(Task, bool)>>, CaptainError> {
    let nodes = c.task_nodes_around(&[&task.id])?;
    let kids = |above: &str| {
        let all = nodes.values().map(|n| &n.task).filter(|t| {
            // The work of a finished one is in the whole, archived or not.
            let dropped = t.archived_at.is_some() && t.intent != TaskIntent::Done;
            t.parent_id.as_deref() == Some(above) && t.intent != TaskIntent::Cancelled && !dropped
        });
        let mut all: Vec<&Task> = all.collect();
        all.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        all
    };
    let mut out = Vec::new();
    let mut open = kids(&task.id);
    while let Some(t) = open.pop() {
        if t.intent != TaskIntent::Done {
            return Ok(None);
        }
        let below = kids(&t.id);
        out.push((t.clone(), !below.is_empty()));
        open.extend(below);
    }
    Ok(Some(out))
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

    /// Every line of tests that the parts of the whole were made with, on its files in `dir`: seen
    /// to pass there or in a part, or run now. `None`: one failed, or it is not known what to run
    /// for some part. Parts that were finished by their tests count most: only those tests tell
    /// when what was merged broke one.
    pub(super) async fn tests_of_whole(
        &self,
        work: &Work<'_>,
        dir: &Path,
    ) -> Result<Option<String>, CaptainError> {
        let seen = self.proven.on(dir).await;
        if proven::tests_failed(&seen) {
            return Ok(None);
        }
        let Some(all) = self.lines_of_parts(work, dir).await? else {
            return Ok(None);
        };
        for (there, here) in &all {
            if proven::saw_pass(&seen, there) || proven::saw_pass(&seen, here) {
                continue;
            }
            if !here.dir.is_dir() || self.run_tests(work, dir, here.clone()).await?.is_none() {
                return Ok(None);
            }
        }
        let lines: Vec<&str> = all.iter().map(|(_, here)| here.line.as_str()).collect();
        Ok((!lines.is_empty()).then(|| lines.join("`, `")))
    }

    /// The lines of tests of every part, where it ran them and at the same place in `dir`. `None`:
    /// the tests of some part are not known, or it is too much to run.
    async fn lines_of_parts(
        &self,
        work: &Work<'_>,
        dir: &Path,
    ) -> Result<Option<Vec<(Again, Again)>>, CaptainError> {
        let TaskPlace::Git { repo, .. } = work.place else {
            return Ok(None);
        };
        let Some(parts) = self.store.query(|c| finished_parts(c, work.task))? else {
            return Ok(None);
        };
        let mut all: Vec<(Again, Again)> = Vec::new();
        for (part, has_parts) in parts {
            if part.no_repo {
                continue;
            }
            let Some(rec) = self.store.query(|c| c.worktree_for_task(&part.id))? else {
                return Ok(None);
            };
            // Its files are not in this whole.
            if Path::new(&rec.repo) != Path::new(repo) {
                continue;
            }
            let lines = self.proven.all_tests_of(&part.id);
            if !has_parts && lines.as_ref().is_none_or(Vec::is_empty) {
                // A walkthrough of a PR, a review: there is nothing in the whole to test.
                if self.changed_nothing(&part.id).await? {
                    continue;
                }
                return Ok(None);
            }
            let Some(lines) = lines else {
                return Ok(None);
            };
            for there in lines {
                let Ok(inside) = there.dir.strip_prefix(&rec.path) else {
                    return Ok(None);
                };
                let here = Again {
                    line: there.line.clone(),
                    dir: dir.join(inside),
                };
                if !all.iter().any(|(_, h)| *h == here) {
                    all.push((there, here));
                }
            }
        }
        Ok((all.len() <= MANY).then_some(all))
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
