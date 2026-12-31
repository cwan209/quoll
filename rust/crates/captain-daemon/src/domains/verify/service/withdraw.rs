//! A check judges a task as it was handed over. When the task's status changes under it, what the
//! person (or a leader) did counts and the check does not (exploratory X2, 12/22: a task set back to
//! todo during its check became done and landed on main when the check passed). Adding a subtask is
//! such a change too: core sets the task back to todo (X1). The event log says whether it happened,
//! so a change that commits while the verdict is being acted on is seen as well.

use std::collections::HashSet;
use std::sync::Arc;

use captain_core::domains::tasks::{LogParams, TaskTreeParams};
use captain_core::{Core, ReadEventsParams, Task, TaskIntent};
use captain_protocol::CaptainError;
use serde_json::Value;

use super::not_checked::Failed;
use super::reworded::reworded_since;
use super::{Flight, Verify};
use crate::domains::scheduler::worker_handover::close_cards;

/// Whether `task_id`'s status was set to anything but verify after event `since`, or a task above it
/// was cancelled: the check of a part went on for four minutes after that (real Claude, 12/31).
fn moved_since(c: &Core, task_id: &str, since: i64) -> Result<bool, CaptainError> {
    if set_since(c, task_id, since, |to| to != "verify")? {
        return Ok(true);
    }
    let mut seen = HashSet::from([task_id.to_owned()]);
    let mut at = c.task_row(task_id)?.parent_id;
    while let Some(id) = at.filter(|id| seen.insert(id.clone())) {
        if set_since(c, &id, since, |to| to == "cancelled")? {
            return Ok(true);
        }
        at = c.task_row(&id)?.parent_id;
    }
    Ok(false)
}

fn set_since(
    c: &Core,
    task_id: &str,
    since: i64,
    to: impl Fn(&str) -> bool,
) -> Result<bool, CaptainError> {
    let events = c.read_events(&ReadEventsParams {
        since,
        limit: Some(10_000),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    Ok(events.iter().any(|e| {
        // The payload holds only the fields that changed.
        let after = e.payload.get("after").and_then(|a| a.get("intent"));
        e.kind == "task.updated" && after.and_then(Value::as_str).is_some_and(&to)
    }))
}

impl Flight {
    pub(super) const fn since(&self) -> i64 {
        match self {
            Self::Commands(since) => *since,
            Self::Panel(p) => p.since,
        }
    }
}

/// Whether event `seq` of the task is Quoll's in the chat, which does what the person said there.
fn by_quoll(c: &Core, task_id: &str, seq: i64) -> Result<bool, CaptainError> {
    let events = c.read_events(&ReadEventsParams {
        since: seq - 1,
        limit: Some(1),
        entity: Some("task".into()),
        entity_id: Some(task_id.to_owned()),
        ..ReadEventsParams::default()
    })?;
    Ok((events.iter()).any(|e| e.seq == seq && e.actor == "captain"))
}

impl Verify {
    pub(super) fn withdrawn(&self, task_id: &str, since: i64) -> Result<bool, CaptainError> {
        self.store.query(|c| moved_since(c, task_id, since))
    }

    /// Drops the task's check if its status changed since the handover. Whether it did.
    pub(super) fn drop_withdrawn(self: &Arc<Self>, task_id: &str) -> Result<bool, CaptainError> {
        let since = self.lock().in_flight.get(task_id).map(Flight::since);
        let Some(since) = since else {
            return Ok(false);
        };
        if !self.withdrawn(task_id, since)? {
            return Ok(false);
        }
        let flight = {
            let mut st = self.lock();
            // Another check may have taken its place meanwhile.
            if st.in_flight.get(task_id).map(Flight::since) != Some(since) {
                return Ok(false);
            }
            self.saved.forget(task_id);
            st.in_flight.remove(task_id)
        };
        if let Some(Flight::Panel(p)) = flight {
            let me = Arc::clone(self);
            tokio::spawn(async move {
                for run in &p.runs {
                    me.stop_quietly(run).await;
                }
            });
        }
        self.note_dropped(task_id)?;
        Ok(true)
    }

    /// `above` was cancelled: nobody waits for the checks of what is under it.
    pub(super) fn drop_below(self: &Arc<Self>, above: &str) -> Result<(), CaptainError> {
        let checked: Vec<String> = self.lock().in_flight.keys().cloned().collect();
        if checked.is_empty() {
            return Ok(());
        }
        for id in self.handed_over_under(above)? {
            if checked.contains(&id) {
                self.drop_withdrawn(&id)?;
            }
        }
        Ok(())
    }

    /// `above` is no longer cancelled, at event `seq`: what was handed over under it is checked.
    pub(super) fn check_below(self: &Arc<Self>, above: &str, seq: i64) -> Result<(), CaptainError> {
        for id in self.handed_over_under(above)? {
            self.on_handover(id, seq)?;
        }
        Ok(())
    }

    fn handed_over_under(&self, above: &str) -> Result<Vec<String>, CaptainError> {
        let p = TaskTreeParams {
            root_id: Some(above.to_owned()),
            ..TaskTreeParams::default()
        };
        let tree = self.store.query(|c| c.task_tree(&p))?;
        Ok((tree.nodes.into_iter())
            .filter(|n| n.task.id != above && n.task.intent == TaskIntent::Verify)
            .map(|n| n.task.id)
            .collect())
    }

    pub(super) fn note_dropped(&self, task_id: &str) -> Result<(), CaptainError> {
        self.note(
            task_id,
            "The task's status changed while it was being verified, so that check was dropped.",
        )
    }

    pub(super) fn note(&self, task_id: &str, text: &str) -> Result<(), CaptainError> {
        tracing::info!(task = task_id, text, "verification");
        let p = LogParams {
            id: task_id.to_owned(),
            kind: "note".into(),
            text: text.to_owned(),
        };
        self.store
            .command_as("system", |c, ctx| c.task_log(ctx, &p))?;
        Ok(())
    }

    /// An agent handed its task over at event `seq`: verify it, unless subtasks under it are still
    /// open. A worker kept on beside its new subtasks (scheduler/split.rs) hands over before they
    /// are done; the task is verified once they are.
    pub(super) fn on_handover(
        self: &Arc<Self>,
        task: String,
        seq: i64,
    ) -> Result<(), CaptainError> {
        // The last check may not have heard yet that the task moved on in between.
        self.drop_withdrawn(&task)?;
        let held = self.move_to(&task, |c, t| {
            let wait = t.intent == TaskIntent::Verify && c.open_work_under(&t.id)?;
            Ok(if wait { TaskIntent::Todo } else { t.intent })
        })?;
        if held {
            return self.note(
                &task,
                "Handed over while subtasks under it are still open: it is verified once they are done.",
            );
        }
        if self.lock().in_flight.contains_key(&task) || self.withdrawn(&task, seq)? {
            return Ok(());
        }
        let closed = (self.store.query(|c| by_quoll(c, &task, seq)))
            .and_then(|settled| close_cards(&self.store, &task, settled));
        if let Err(err) = closed {
            tracing::warn!(task, error = %err, "could not close the card of a worker that stopped");
        }
        let me = Arc::clone(self);
        tokio::spawn(async move {
            me.about_to_check(&task, "handed over");
            if let Err(err) = me.verify_since(&task, None, None, seq, false).await {
                tracing::error!(task, error = %err, "automatic verification failed to start");
                me.not_checked(&task, Failed::ToStart, &err);
            }
        });
        Ok(())
    }

    /// Its agents were stopped for the archive and its directory is gone: whatever part of the
    /// check is still under way must not go on, or stand in the way of a new one.
    pub(super) fn drop_archived(&self, tasks: &[String]) {
        for id in tasks {
            if self.lock().in_flight.remove(id).is_some() {
                self.saved.forget(id);
            }
        }
    }

    /// Archiving stopped the check of a task that was being verified: it starts anew (D13).
    pub(super) fn on_restored(
        self: &Arc<Self>,
        tasks: Vec<String>,
        seq: i64,
    ) -> Result<(), CaptainError> {
        for id in tasks {
            let task = self.store.query(|c| c.task_get(&id))?.task.task;
            if task.intent == TaskIntent::Verify {
                self.on_handover(id, seq)?;
            }
        }
        Ok(())
    }

    /// The check of a task handed over at event `since` passed: the task is done, unless its status
    /// changed since or work under it is still open. False if its text changed after event `worded`
    /// instead, so that it has to be checked again.
    pub(super) fn pass(
        &self,
        task_id: &str,
        since: i64,
        worded: i64,
    ) -> Result<bool, CaptainError> {
        let mut counts = true;
        self.move_to(task_id, |c, task| {
            if moved_since(c, &task.id, since)? {
                return Ok(task.intent);
            }
            if reworded_since(c, &task.id, worded)? {
                counts = false;
                return Ok(task.intent);
            }
            Ok(match task.intent {
                TaskIntent::Verify if c.open_work_under(&task.id)? => TaskIntent::Todo,
                TaskIntent::Verify => TaskIntent::Done,
                // A person re-verifying a task that an earlier fail sent back to todo (TUI `t`)
                // means it to finish on a pass too (Mac mini 12/17), unless subtasks under it,
                // drafts included, are still open. So does one who has a blocked task checked.
                TaskIntent::Todo | TaskIntent::Blocked if !open_kids(c, &task.id)? => {
                    TaskIntent::Done
                }
                other => other,
            })
        })?;
        Ok(counts)
    }

    /// Sets the status `next` picks, deciding and writing in one step: nothing commits in between,
    /// so a subtask added as the verdict lands is either seen here or reopens the done task itself.
    /// Whether it changed.
    pub(super) fn move_to(
        &self,
        task_id: &str,
        next: impl FnOnce(&Core, &Task) -> Result<TaskIntent, CaptainError>,
    ) -> Result<bool, CaptainError> {
        // A task's worker is stopped by the finished-tasks job, as for one finished any other way.
        self.store.move_task(task_id, next)
    }

    pub(super) fn open_kids(&self, task_id: &str) -> Result<bool, CaptainError> {
        self.store.query(|c| open_kids(c, task_id))
    }
}

/// Whether a subtask, drafts included, is neither done nor cancelled.
fn open_kids(c: &Core, task_id: &str) -> Result<bool, CaptainError> {
    Ok(c.task_nodes_around(&[task_id])?.values().any(|n| {
        n.task.parent_id.as_deref() == Some(task_id)
            && n.task.archived_at.is_none()
            && !matches!(n.task.intent, TaskIntent::Done | TaskIntent::Cancelled)
    }))
}

#[cfg(test)]
mod tests;
