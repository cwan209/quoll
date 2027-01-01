//! The check of work that passed one and got more since: a criterion with new words, one more wish,
//! a few commits. One wish 31 s after a pass of 8 of 8 had the whole of it checked again (real
//! Claude, 12/31), and Luke wants one check to be enough. So the verifier is told what passed and
//! what came since, and looks at that.

use std::collections::HashSet;
use std::path::Path;

use captain_core::{Core, Event, ReadEventsParams, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::Verify;
use super::mended::{HELD, Mended, marked};
use super::only_answered::since_done;
use super::only_merged::answered_since;
use super::person::{answers, asks_something, logged};
use super::reworded::{own_words_since, redecided_since};
use crate::domains::git::worktrees::OwnWork;
use crate::domains::policies::typed_input::{RELAY_MARK, TYPED_MARK};

/// What the words of a task got since it passed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Words {
    criteria: Vec<String>,
    brief: Vec<String>,
    /// What the person asked for or answered.
    person: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Added {
    /// What the check that passed said of each criterion.
    lines: Vec<String>,
    words: Words,
    checked: String,
    committed: bool,
    /// The event with which the check that passed began.
    pub since: i64,
}

/// A check that looks at a part of the work only.
#[derive(Debug, Clone)]
pub(super) enum Part {
    Repair(Mended),
    Added(Added),
}

/// The items of a text without their numbers: a line, with the indented ones under it.
fn items(text: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(last) = all.last_mut().filter(|_| l.starts_with([' ', '\t'])) {
            last.push('\n');
            last.push_str(l.trim_end());
            continue;
        }
        let rest = l.trim_start_matches(|c: char| c.is_ascii_digit());
        let bare = rest
            .strip_prefix(['.', ')', '、'])
            .filter(|_| rest.len() < l.len());
        all.push(bare.unwrap_or(l).trim().to_owned());
    }
    all
}

/// The items of `now` that `before` did not have. `None` where it has none of the old ones.
fn new_items(before: &str, now: &str) -> Option<Vec<String>> {
    let old: HashSet<String> = items(before).into_iter().collect();
    let all = items(now);
    let count = all.len();
    let new: Vec<String> = all.into_iter().filter(|i| !old.contains(i)).collect();
    (new.len() < count).then_some(new)
}

/// What `field` got in `changes`, where it reads `now`.
fn grown(changes: &[Event], field: &str, now: &str) -> Option<Vec<String>> {
    let text = |when: &str, e: &Event| e.payload.get(when).and_then(|t| t.get(field)).cloned();
    let Some(first) = changes.iter().find(|e| text("after", e).is_some()) else {
        return Some(Vec::new());
    };
    let before = text("before", first)?;
    new_items(before.as_str()?, now)
}

/// When the verifier of `last` started. Not when the task was done last: a small one is done on its
/// tests, and what they said of a new wish no verifier saw. The next one was told that all it was
/// not told of had passed (exploratory round 289). The commit kept in `refs/captain/passed` is of this
/// check or, where its pass did not count, of an earlier one: then the diff only shows more.
fn began(c: &Core, last: &Verdict) -> Result<Option<i64>, CaptainError> {
    let of_run = c.read_events(&ReadEventsParams {
        since: 0,
        limit: Some(1),
        entity: Some("run".into()),
        entity_id: last.verifier_run_id.clone(),
        ..ReadEventsParams::default()
    })?;
    Ok(of_run.first().map(|e| e.seq))
}

/// The last check of a verifier, of a task that is or was done, and what its words got since. `None`: it has none, or
/// nobody can tell here what changed.
fn passed_before(c: &Core, task_id: &str) -> Result<Option<(Verdict, Words, i64)>, CaptainError> {
    if since_done(c, task_id)?.is_none_or(|e| e.actor != "system") {
        return Ok(None);
    }
    let last = c
        .verdict_list(task_id)?
        .into_iter()
        .find(|v| v.stage == VerdictStage::Verifier);
    // One that no verifier gave says nothing of each criterion.
    let Some(last) = last.filter(|v| {
        v.result == VerdictResult::Pass
            && v.verifier_run_id.is_some()
            && marked(&v.summary, "- [unchecked]").is_empty()
    }) else {
        return Ok(None);
    };
    let Some(seq) = began(c, &last)? else {
        return Ok(None);
    };
    if redecided_since(c, task_id, seq)? {
        return Ok(None);
    }
    let changes = own_words_since(c, task_id, seq)?;
    let task = c.task_get(task_id)?.task.task;
    let (Some(criteria), Some(brief)) = (
        grown(&changes, "acceptance", &task.acceptance),
        grown(&changes, "brief", &task.brief),
    ) else {
        return Ok(None);
    };
    let asks = answered_since(c, task_id, &last)?;
    let mut person = answers(&asks);
    // Something else than a question: nobody can tell here what it changed.
    if person.len() < asks.len() {
        return Ok(None);
    }
    person.extend(logged(c, task_id)?.iter().filter_map(|i| {
        let note = captain_protocol::renamed(i.text.strip_prefix("note: ")?);
        let theirs = note.starts_with(TYPED_MARK) || note.starts_with(RELAY_MARK);
        (i.seq > seq && theirs && asks_something(&note)).then(|| note.to_string())
    }));
    let words = Words {
        criteria,
        brief,
        person,
    };
    Ok(Some((last, words, seq)))
}

fn list(head: &str, lines: &[String]) -> Option<String> {
    (!lines.is_empty()).then(|| format!("{head}\n- {}", lines.join("\n- ")))
}

impl Added {
    fn since(&self) -> String {
        let came = if self.committed {
            format!(
                "Since then came: `git log --oneline {0}..HEAD`, `git diff {0}..HEAD`. What subtasks finished since then were asked for is part of that change.",
                self.checked
            )
        } else {
            "Nothing was committed since then.".to_owned()
        };
        let parts = [
            Some(came),
            list(
                "Criteria that are new, or have new words:",
                &self.words.criteria,
            ),
            list("New in the brief:", &self.words.brief),
            list("What the person said since:", &self.words.person),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join("\n\n")
    }

    fn to_judge(&self) -> String {
        let said = if self.lines.is_empty() {
            String::new()
        } else {
            format!(" It said:\n{}", self.lines.join("\n"))
        };
        format!(
            "## Passed before\n\nThis task passed its whole check at commit {}.{said}\n\n{}\n\nThe size of this check follows the size of that change. Check each criterion named above by its words now, and what the person asked for since. Then read the diff, decide which other criteria it could have changed, and check those, with the repository's own tests once where no record below shows them passed. Every other criterion is [pass] with \"{HELD}\" on its line: run no command for it and open no page. What you find wrong on the way counts as ever.",
            self.checked,
            self.since()
        )
    }

    fn to_break(&self) -> String {
        format!(
            "## Tried before\n\nAn earlier check tried the whole program like this at commit {}, and it held.\n\n{}\n\nThe size of this check follows the size of that change: about three tries, all for what is new and what the diff touches. Do not go through the rest of the program again, and do not run the repository's whole suite: another verifier sees to that.",
            self.checked,
            self.since()
        )
    }
}

impl Part {
    pub(super) fn to_judge(&self) -> String {
        match self {
            Self::Repair(m) => m.to_judge(),
            Self::Added(a) => a.to_judge(),
        }
    }

    pub(super) fn to_break(&self) -> String {
        match self {
            Self::Repair(m) => m.to_break(),
            Self::Added(a) => a.to_break(),
        }
    }

    /// What has to be looked at, whatever the verdict says of it.
    pub(super) fn must_see(self) -> Vec<String> {
        match self {
            Self::Repair(m) => m.faults,
            Self::Added(a) => a.words.criteria,
        }
    }
}

impl Verify {
    /// `None` where the task is to be checked whole.
    pub(super) async fn only_part(
        &self,
        task: &Task,
        own: &OwnWork,
        path: &str,
    ) -> Result<Option<Part>, CaptainError> {
        if let Some(m) = self.mended(task, own, path).await? {
            return Ok(Some(Part::Repair(m)));
        }
        Ok(self.added(task, own, path).await?.map(Part::Added))
    }

    async fn added(
        &self,
        task: &Task,
        own: &OwnWork,
        path: &str,
    ) -> Result<Option<Added>, CaptainError> {
        let (passed, rec) = self
            .store
            .query(|c| Ok((passed_before(c, &task.id)?, c.worktree_for_task(&task.id)?)))?;
        let (Some((last, words, seq)), Some(rec)) = (passed, rec) else {
            return Ok(None);
        };
        let dirty = self.worktrees.left_uncommitted(Path::new(path)).await?;
        if !dirty.is_empty() {
            return Ok(None);
        }
        let since = self
            .worktrees
            .went_on_from_pass(Path::new(&rec.repo), &task.id, &own.base)
            .await;
        // The same work by the same words: somebody wants it looked at afresh.
        let since = since.filter(|s| s.1 || words != Words::default());
        Ok(since.map(|(checked, committed)| Added {
            lines: marked(&last.summary, "- [pass]"),
            words,
            checked,
            committed,
            since: seq,
        }))
    }
}

#[cfg(test)]
#[path = "added_tests.rs"]
mod tests;
