//! The check of work that failed one and was mended. A fresh verifier went through the whole program
//! again after each repair, ten minutes a round, while the repair was a few lines (real Claude,
//! 12/27). So it is told what the last check said and what came since, and looks at that.

use std::path::Path;

use captain_core::domains::runs::RunListParams;
use captain_core::{Core, RunRole, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::Verify;
use super::only_merged::{answered_since, new_criteria};
use super::person;
use crate::domains::git::worktrees::OwnWork;

/// On the line of a criterion that was not looked at again.
pub(super) const HELD: &str = "held before the repair";

/// What the check before found, where this one looks only at the repair.
#[derive(Debug, Clone)]
pub(super) struct Mended {
    /// The lines on what did not hold.
    pub faults: Vec<String>,
    /// Every line on a criterion.
    lines: Vec<String>,
    /// What the person answered since. A leader often asks them what to do about a fault, and one
    /// such answer had the whole program checked again (real Claude, 12/27).
    answers: Vec<String>,
    /// The criteria that read otherwise since.
    reworded: Vec<String>,
    checked: String,
    /// Whether a commit came since. A repair may be in the words alone.
    committed: bool,
}

fn marked(summary: &str, mark: &str) -> Vec<String> {
    let lines = summary.lines().map(str::trim);
    let marked = lines.filter(|l| l.starts_with(mark));
    marked.map(str::to_owned).collect()
}

/// What did not hold. A fault in what only a subtask asks for has no criterion of this task to mark:
/// 14 of 14 held, the first sentence named the fault, and everything was checked again (real Claude,
/// 12/27).
fn faults(v: &Verdict) -> Vec<String> {
    let named = marked(&v.summary, "- [fail]");
    // One that is counted and not named could be anything.
    if !named.is_empty() || v.passed != v.total {
        return named;
    }
    let head = v.summary.lines().map(str::trim);
    let head = head.take_while(|l| !l.starts_with("- [") && !l.starts_with("Details:"));
    head.filter(|l| !l.is_empty())
        .map(|l| format!("- {l}"))
        .collect()
}

/// Whether `last` is all that its check said, and no check began after it: one that ended without a
/// verdict moved the commit that is kept as looked at.
fn stands_alone(
    c: &Core,
    task_id: &str,
    last: &Verdict,
    older: Option<&Verdict>,
) -> Result<bool, CaptainError> {
    let runs = c.run_list(&RunListParams {
        task_id: Some(task_id.to_owned()),
        limit: Some(500),
        ..RunListParams::default()
    })?;
    let mut checks = runs.items.iter().filter(|r| r.role == RunRole::Verifier);
    let its = checks
        .clone()
        .find(|r| Some(&r.id) == last.verifier_run_id.as_ref());
    Ok(
        its.is_some_and(|r| older.is_none_or(|o| o.created_at < r.created_at))
            && !checks.any(|r| r.created_at > last.created_at),
    )
}

/// The last check, when it failed with a line for each criterion and what it judged by still holds,
/// but for the criteria named with it.
fn failed_before(c: &Core, task_id: &str) -> Result<Option<(Verdict, Vec<String>)>, CaptainError> {
    let mut all = c
        .verdict_list(task_id)?
        .into_iter()
        .filter(|v| v.stage == VerdictStage::Verifier);
    let (last, older) = (all.next(), all.next());
    let Some(last) = last.filter(|v| {
        v.result == VerdictResult::Partial
            && !v.summary.contains("Goal not reached")
            && !faults(v).is_empty()
            && marked(&v.summary, "- [unchecked]").is_empty()
    }) else {
        return Ok(None);
    };
    if !stands_alone(c, task_id, &last, older.as_ref())? {
        return Ok(None);
    }
    Ok(new_criteria(c, task_id, &last)?.map(|new| (last, new)))
}

impl Mended {
    fn since(&self) -> String {
        let mut repair = if self.committed {
            format!(
                "Since then came the repair: `git log --oneline {0}..HEAD`, `git diff {0}..HEAD`.",
                self.checked
            )
        } else {
            "Nothing was committed since then.".to_owned()
        };
        if !self.reworded.is_empty() {
            repair = format!(
                "{repair} These criteria have new words since then. They count as part of the change: check each by its new words, whatever the earlier check said of it:\n- {}\n\n",
                self.reworded.join("\n- ")
            );
        }
        if self.answers.is_empty() {
            return repair;
        }
        format!(
            "{repair} The person also answered since then. What they ask for there is part of the change, and what they accept as it is counts as no fault any more:\n- {}\n\n",
            self.answers.join("\n- ")
        )
    }

    /// For the verifier that goes through the criteria.
    pub(super) fn to_judge(&self) -> String {
        format!(
            "## Checked before the repair\n\nAn earlier check went through all of this at commit {}, by the same criteria as now{}. It said:\n{}\n\n{} The size of this check follows the size of that change. See first that each thing that did not hold is mended, the way the person meets it, and also wherever else the program does the same. Then read the diff, decide which criteria it could have changed, and check those, with the repository's own tests once where no record below shows them passed. Every other criterion is [pass] with \"{HELD}\" on its line: run no command for it and open no page. What you find wrong on the way counts as ever.",
            self.checked,
            if self.reworded.is_empty() {
                ""
            } else {
                ", but for those named below"
            },
            self.lines.join("\n"),
            self.since()
        )
    }

    /// For the one that only makes things go wrong.
    pub(super) fn to_break(&self) -> String {
        format!(
            "## Tried before the repair\n\nAn earlier check tried the whole program like this at commit {}, and found:\n{}\n\n{} The size of this check follows the size of that change. Make each of these go wrong again, in every place where the same can happen, and then what the diff touches. That is about one try for each of these and two or three for the diff. Do not go through the rest of the program again, and do not run the repository's whole suite: another verifier sees to that.",
            self.checked,
            self.faults.join("\n"),
            self.since()
        )
    }
}

impl Verify {
    /// `None` where the task is to be checked whole.
    pub(super) async fn mended(
        &self,
        task: &Task,
        own: &OwnWork,
        path: &str,
    ) -> Result<Option<Mended>, CaptainError> {
        let (last, rec) = self
            .store
            .query(|c| Ok((failed_before(c, &task.id)?, c.worktree_for_task(&task.id)?)))?;
        let (Some((last, reworded)), Some(rec)) = (last, rec) else {
            return Ok(None);
        };
        let asks = self.store.query(|c| answered_since(c, &task.id, &last))?;
        let answers = person::answers(&asks);
        // Something else than a question: nobody can tell here what it changed.
        if answers.len() < asks.len() {
            return Ok(None);
        }
        let dirty = self.worktrees.left_uncommitted(Path::new(path)).await?;
        if !dirty.is_empty() {
            return Ok(None);
        }
        let since = self
            .worktrees
            .went_on_from(Path::new(&rec.repo), &task.id, &own.base);
        let mut lines = marked(&last.summary, "- [");
        if marked(&last.summary, "- [fail]").is_empty() {
            lines.splice(0..0, faults(&last));
        }
        // Its first line says how many hold when it listed only those that do not.
        if marked(&last.summary, "- [pass]").is_empty() {
            lines.push("Every other criterion held.".to_owned());
        }
        // The same work by the same words: somebody wants it looked at afresh.
        let since = since.await.filter(|s| s.1 || !reworded.is_empty());
        Ok(since.map(|(checked, committed)| Mended {
            faults: faults(&last),
            lines,
            answers,
            reworded,
            checked,
            committed,
        }))
    }
}

#[cfg(test)]
#[path = "mended_tests.rs"]
mod tests;
