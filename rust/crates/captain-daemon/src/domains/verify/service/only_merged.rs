//! A task that passed its check and then only took in other work: a conflict its agent solved, or a
//! merge Quoll made. Its agent looks only at what the merge could have broken
//! (`git/send_back.rs`), and so does its verifier, who is told what came since: a second check of
//! the whole would miss evidence that nobody was asked for.

use std::path::Path;

use captain_core::{
    Ask, AskKind, Core, Event, ReadEventsParams, Task, Verdict, VerdictResult, VerdictStage,
};
use captain_protocol::CaptainError;

use super::Verify;
use super::person::{answered, asks_something, logged};
use super::reworded::{new_criteria_since, reworded_since};
use crate::domains::git::worktrees::{OwnWork, Since};
use crate::domains::policies::typed_input::{RELAY_MARK, TYPED_MARK};

const VERDICT: &str = "task.verdict_recorded";

/// The check that made the task done, when what it was judged by still holds: the same criteria,
/// brief and decisions, and no new words of the person.
pub(super) fn still_holds(c: &Core, task_id: &str) -> Result<Option<Verdict>, CaptainError> {
    let last = c
        .verdict_list(task_id)?
        .into_iter()
        .find(|v| v.stage == VerdictStage::Verifier);
    let Some(last) = last.filter(|v| v.result == VerdictResult::Pass) else {
        return Ok(None);
    };
    let done = |later: &[Event]| {
        later.iter().any(|e| {
            let to = e.payload.get("after").and_then(|a| a.get("intent"));
            e.kind == "task.updated" && to.is_some_and(|i| i == "done")
        })
    };
    let holds =
        unchanged_since(c, task_id, &last, done)? && answered_since(c, task_id, &last)?.is_empty();
    Ok(holds.then_some(last))
}

/// The questions the person answered after `last`, but for a "may I".
pub(super) fn answered_since(
    c: &Core,
    task_id: &str,
    last: &Verdict,
) -> Result<Vec<Ask>, CaptainError> {
    let mut all = answered(c, task_id)?;
    all.retain(|a| {
        a.kind != AskKind::Permission
            && a.answered_at.as_ref().is_some_and(|t| *t > last.created_at)
    });
    Ok(all)
}

/// The criteria with new words since `last` (`new_criteria_since`), where the brief, the decisions
/// and the person's requests are those it was judged by. Their answers are not looked at
/// (`answered_since`).
pub(super) fn new_criteria(
    c: &Core,
    task_id: &str,
    last: &Verdict,
) -> Result<Option<Vec<String>>, CaptainError> {
    match events_since(c, task_id, last)?.first() {
        Some(e) if !asked_since(c, task_id, e.seq)? => new_criteria_since(c, task_id, e.seq),
        _ => Ok(None),
    }
}

/// `also`: what else must be true of the task's events from the verdict on.
fn unchanged_since(
    c: &Core,
    task_id: &str,
    last: &Verdict,
    also: impl Fn(&[Event]) -> bool,
) -> Result<bool, CaptainError> {
    let later = events_since(c, task_id, last)?;
    let Some(seq) = later.first().map(|e| e.seq) else {
        return Ok(false);
    };
    Ok(also(&later) && !reworded_since(c, task_id, seq)? && !asked_since(c, task_id, seq)?)
}

/// The task's events from the one that recorded `last` on; none when that is not found.
fn events_since(c: &Core, task_id: &str, last: &Verdict) -> Result<Vec<Event>, CaptainError> {
    let mut events = c.read_events(&ReadEventsParams {
        since: 0,
        limit: Some(10_000),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    let Some(at) = events.iter().rposition(|e| {
        let id = e.payload.get("verdict").and_then(|v| v.get("id"));
        e.kind == VERDICT && id.is_some_and(|i| *i == last.id)
    }) else {
        return Ok(Vec::new());
    };
    Ok(events.split_off(at))
}

/// Whether the person asked something of the task after event `seq`.
fn asked_since(c: &Core, task_id: &str, seq: i64) -> Result<bool, CaptainError> {
    Ok(logged(c, task_id)?.iter().any(|i| {
        i.seq > seq
            && i.text.strip_prefix("note: ").is_some_and(|n| {
                let n = captain_protocol::renamed(n);
                (n.starts_with(TYPED_MARK) || n.starts_with(RELAY_MARK)) && asks_something(&n)
            })
    }))
}

fn section(since: &Since, v: &Verdict) -> String {
    let score = match (v.passed, v.total) {
        (Some(p), Some(t)) => format!(" ({p} of {t} criteria)"),
        _ => String::new(),
    };
    let mut came: Vec<String> = since
        .merges
        .iter()
        .map(|(sha, files)| {
            if files.is_empty() {
                format!("- Merge {sha}: git made it without a conflict.")
            } else {
                let files: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
                format!(
                    "- Merge {sha}, with a conflict solved by hand in {}. `git show --remerge-diff {sha}` shows the two sides and what was made of them.",
                    files.join(", ")
                )
            }
        })
        .collect();
    came.extend(since.own.iter().map(|c| format!("- Commit {c}.")));
    format!(
        "## Checked before\n\nThis task passed its check{score} at commit {}, by the same criteria and requests as now. Since then its branch only took in other work:\n{}\n\nDo not check the whole task again: the size of this check follows the size of that change. Read what was solved by hand and the commits listed, and see that both sides' work survived. Then decide which criteria these, or the work that was merged in, could have changed, and check only those, with the repository's own tests once where no record below shows them passed. Every other criterion is [pass] with \"held before the merge\" on its line: run no command for it and open no page. A change of either side that got lost is [fail] for the criterion it belongs to.",
        since.checked,
        came.join("\n")
    )
}

impl Verify {
    /// Empty where the task is to be checked whole.
    pub(super) async fn only_merged(
        &self,
        task: &Task,
        own: &OwnWork,
        path: &str,
    ) -> Result<String, CaptainError> {
        let (passed, rec) = self
            .store
            .query(|c| Ok((still_holds(c, &task.id)?, c.worktree_for_task(&task.id)?)))?;
        let (Some(passed), Some(rec)) = (passed, rec) else {
            return Ok(String::new());
        };
        if !self
            .worktrees
            .left_uncommitted(Path::new(path))
            .await?
            .is_empty()
        {
            return Ok(String::new());
        }
        let repo = Path::new(&rec.repo);
        let since = self.worktrees.since_checked(repo, &task.id, &own.base);
        Ok(since
            .await
            .map_or_else(String::new, |s| section(&s, &passed)))
    }
}

#[cfg(test)]
#[path = "only_merged_tests.rs"]
mod tests;
