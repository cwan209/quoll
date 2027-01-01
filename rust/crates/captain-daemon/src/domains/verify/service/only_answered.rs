//! A finished task that was opened again for comments on its diff, and whose agent answered them
//! without a change: the work is the one that passed. A new check of it kept the task, and all that
//! wait for it, away from done for nothing (Luke, 12/29).
//! The same holds when what came under it since changed nothing, such as a walkthrough of its PR
//! (Luke, 12/31). Because of that check, Quoll was told to make a new main task for one.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use captain_core::{
    CommentListParams, CommentThread, Core, Event, ReadEventsParams, Task, TaskIntent,
    VerdictResult,
};
use captain_protocol::CaptainError;

use super::person::{answered, logged};
use super::reworded::reworded_since;
use super::{Flight, TaskPlace, Verify, VerifyOut};
use crate::domains::code_comments::noted;
use crate::domains::policies::typed_input::{RELAY_MARK, TYPED_MARK};

/// The task's last way to done, and what came after it. None when it was undone since by more than
/// opening it again: cancelled, or a check that did not pass.
pub(super) fn since_done(c: &Core, task_id: &str) -> Result<Option<Event>, CaptainError> {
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

/// The subtasks without parts of their own, on every level, that came or moved since the task was
/// done, when they are all that anybody asked of it since. `None`: there is more.
fn only_new_parts(c: &Core, task_id: &str) -> Result<Option<Vec<Task>>, CaptainError> {
    let Some(done) = since_done(c, task_id)? else {
        return Ok(None);
    };
    let nodes = c.task_nodes_around(&[task_id])?;
    let mut new = Vec::new();
    let mut open = vec![task_id.to_owned()];
    while let Some(id) = open.pop() {
        if more_asked(c, &id, &done)? {
            return Ok(None);
        }
        for n in nodes.values() {
            let t = &n.task;
            if t.parent_id.as_ref() != Some(&id)
                || t.archived_at.is_some()
                || !moved_after(c, &t.id, done.seq)?
            {
                continue;
            }
            if n.child_count == 0 {
                new.push(t.clone());
            } else if t.intent == TaskIntent::Done {
                open.push(t.id.clone());
            } else {
                return Ok(None);
            }
        }
    }
    Ok(Some(new))
}

/// Whether the person told the task anything since `done`, or its words changed.
fn more_asked(c: &Core, task_id: &str, done: &Event) -> Result<bool, CaptainError> {
    let asked = logged(c, task_id)?.iter().any(|i| {
        let note = i.text.strip_prefix("note: ").map(captain_protocol::renamed);
        i.seq > done.seq
            && note.is_some_and(|n| n.starts_with(TYPED_MARK) || n.starts_with(RELAY_MARK))
    });
    let mut answers = answered(c, task_id)?.into_iter();
    let told = answers.any(|a| a.answered_at.is_some_and(|t| t >= done.ts));
    Ok(asked || told || reworded_since(c, task_id, done.seq)?)
}

/// Whether it was work under the task that opened it again after it was done, and nobody's word.
fn opened_by_work(c: &Core, task_id: &str) -> Result<bool, CaptainError> {
    let Some(done) = since_done(c, task_id)? else {
        return Ok(false);
    };
    let since = c.read_events(&ReadEventsParams {
        since: done.seq,
        limit: Some(10_000),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    let was_done = |e: &&Event| {
        let was = e.payload.get("before").and_then(|t| t.get("intent"));
        was.is_some_and(|i| i == "done")
    };
    let opened = since.iter().find(was_done);
    Ok(opened.is_some_and(|e| e.payload.contains_key("by")))
}

/// Whether the task was made after event `seq`, or its status changed since.
pub(super) fn moved_after(c: &Core, task_id: &str, seq: i64) -> Result<bool, CaptainError> {
    let since = c.read_events(&ReadEventsParams {
        since: seq,
        limit: Some(10_000),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    let of = |e: &Event, when: &str| e.payload.get(when).and_then(|t| t.get("intent")).cloned();
    Ok(since
        .iter()
        .any(|e| e.kind == "task.created" || of(e, "before") != of(e, "after")))
}

impl Verify {
    /// Whether subtasks that changed no file, or are gone again, are all that is new under the task
    /// since it was done.
    async fn only_looked(&self, task_id: &str) -> Result<bool, CaptainError> {
        let Some(new) = self.store.query(|c| only_new_parts(c, task_id))? else {
            return Ok(false);
        };
        for t in &new {
            if t.intent == TaskIntent::Cancelled {
                continue;
            }
            if t.intent != TaskIntent::Done || !self.changed_nothing(&t.id).await? {
                return Ok(false);
            }
        }
        Ok(!new.is_empty() || self.store.query(|c| opened_by_work(c, task_id))?)
    }

    /// Whether the branch of a task holds no change of a file. False when that is not known.
    pub(super) async fn changed_nothing(&self, id: &str) -> Result<bool, CaptainError> {
        let TaskPlace::Git { path, .. } = self.worktrees.place(id).await? else {
            return Ok(false);
        };
        let own = self.worktrees.own_work_of(id).await?;
        let Some(own) = own.filter(|o| o.landed.is_empty()) else {
            return Ok(false);
        };
        Ok(self.worktrees.same_as(Path::new(&path), &own.base).await)
    }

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
        let mut on_main = false;
        let why = if self.store.query(|c| only_comments(c, &task.id))? {
            "the comments on its code were answered, and nothing changed since it passed."
        } else if self.only_looked(&task.id).await? {
            // All of it was merged on GitHub since, and nothing here differs from there: only its
            // branch moved, as it took in what others merged.
            on_main = self.changed_nothing(&task.id).await?;
            "what was added under it changed no file, and neither did anything else since it passed."
        } else {
            return Ok(None);
        };
        let passed = self.worktrees.checked_commit(Path::new(repo), &task.id);
        let Some(passed) = passed.await else {
            return Ok(None);
        };
        let left = self.worktrees.left_uncommitted(Path::new(path)).await?;
        let state = self.worktrees.state_of(place).await?;
        let moved = state.lines().next().map(str::trim) != Some(passed.as_str());
        if !left.is_empty() || (moved && !on_main) {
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
        self.note(&task.id, &format!("Done again without a new check: {why}"))?;
        Ok(Some(VerifyOut::none()))
    }
}

#[cfg(test)]
#[path = "only_answered_tests.rs"]
mod tests;
