//! A finished task that was opened again for comments on its diff, and whose agent answered them
//! without a change: the work is the one that passed. A new check of it kept the task, and all that
//! wait for it, away from done for nothing (Luke, 12/29).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use captain_core::{
    CommentListParams, CommentThread, Core, Event, ReadEventsParams, Task, VerdictResult,
};
use captain_protocol::CaptainError;

use super::person::{answered, logged};
use super::reworded::reworded_since;
use super::{Flight, TaskPlace, Verify, VerifyOut};
use crate::domains::code_comments::noted;
use crate::domains::policies::typed_input::{RELAY_MARK, TYPED_MARK};

/// The task's last way to done, and what came after it. None when it was undone since by more than
/// opening it again: cancelled, or a check that did not pass.
fn since_done(c: &Core, task_id: &str) -> Result<Option<Event>, CaptainError> {
    let mut events = c.read_events(&ReadEventsParams {
        since: 0,
        limit: Some(10_000),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    let became = |e: &Event, what: &str| {
        let to = e.payload.get("after").and_then(|a| a.get("intent"));
        e.kind == "task.updated" && to.is_some_and(|i| i == what)
    };
    let Some(at) = events.iter().rposition(|e| became(e, "done")) else {
        return Ok(None);
    };
    let undone = |e: &Event| {
        let result = e.payload.get("verdict").and_then(|v| v.get("result"));
        became(e, "cancelled") || result.is_some_and(|r| r != VerdictResult::Pass.as_str())
    };
    let undone = events[at..].iter().any(undone);
    Ok((!undone).then(|| events.swap_remove(at)))
}

/// Whether an agent had the last word in it.
fn has_answer(t: &CommentThread) -> bool {
    (t.comments.last()).is_some_and(|c| c.author.starts_with("run:"))
}

/// Whether comments on the diff are all that anybody asked of the task since it was done, and each
/// has its answer.
fn only_comments(c: &Core, task_id: &str) -> Result<bool, CaptainError> {
    let Some(done) = since_done(c, task_id)? else {
        return Ok(false);
    };
    let threads = c.comment_list(&CommentListParams {
        task_id: Some(task_id.to_owned()),
        ..CommentListParams::default()
    })?;
    let new: Vec<&CommentThread> = threads
        .iter()
        .filter(|t| t.code.is_some() && t.updated_at >= done.ts)
        .collect();
    if new.is_empty() || !new.iter().all(|t| has_answer(t)) {
        return Ok(false);
    }
    let known: HashSet<String> = new.iter().map(|t| noted(t)).collect();
    let more = logged(c, task_id)?.iter().any(|i| {
        let note = i.text.strip_prefix("note: ").map(captain_protocol::renamed);
        i.seq > done.seq
            && note.is_some_and(|n| {
                let asked = n.starts_with(TYPED_MARK) || n.starts_with(RELAY_MARK);
                let said = n.split_once(": ").map_or("", |(_, said)| said);
                asked && !known.iter().any(|k| said.starts_with(k.as_str()))
            })
    });
    let answers = answered(c, task_id)?;
    let told = (answers.iter()).any(|a| a.answered_at.as_ref().is_some_and(|t| *t >= done.ts));
    Ok(!more && !told && !reworded_since(c, task_id, done.seq)?)
}

impl Verify {
    /// Finishes the task on the check it passed before. `None`: it is to be checked.
    pub(super) async fn only_answered(
        self: &Arc<Self>,
        task: &Task,
        place: &TaskPlace,
        since: i64,
    ) -> Result<Option<VerifyOut>, CaptainError> {
        let TaskPlace::Git { repo, path, .. } = place else {
            return Ok(None);
        };
        let worded = self.log_head();
        if !self.store.query(|c| only_comments(c, &task.id))? {
            return Ok(None);
        }
        let passed = self.worktrees.checked_commit(Path::new(repo), &task.id);
        let Some(passed) = passed.await else {
            return Ok(None);
        };
        let left = self.worktrees.left_uncommitted(Path::new(path)).await?;
        let state = self.worktrees.state_of(place).await?;
        if !left.is_empty() || state.lines().next().map(str::trim) != Some(passed.as_str()) {
            return Ok(None);
        }
        // The task moved on while git looked.
        self.drop_withdrawn(&task.id)?;
        if !self.in_commands(&task.id, since) {
            return Ok(Some(VerifyOut::none()));
        }
        let _acting = self.acting.read().await;
        // Its status is about to change by this, which must not drop itself for it.
        self.lock().in_flight.remove(&task.id);
        if !self.pass(&task.id, since, worded)? {
            let mut st = self.lock();
            st.in_flight
                .entry(task.id.clone())
                .or_insert(Flight::Commands(since));
            return Ok(None);
        }
        self.saved.done(&task.id, 0);
        self.note(
            &task.id,
            "Done again without a new check: the comments on its code were answered, and nothing changed since it passed.",
        )?;
        Ok(Some(VerifyOut::none()))
    }
}

#[cfg(test)]
#[path = "only_answered_tests.rs"]
mod tests;
