//! What happened in the trees that a leader is to hear of.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use captain_core::domains::tasks::TaskNodes;
use captain_core::{RunRole, TaskNode, TaskPhase};
use captain_protocol::CaptainError;
use serde_json::Value;

use super::Leaders;
use super::waking::News;
use crate::domains::git::integration::CONFLICT_NOTE;
use crate::domains::git::send_back::logged;
use crate::domains::runs::ended_for_restart;
use crate::run_control::short_id;

/// The top of the task's tree.
fn root_of<'a>(nodes: &'a HashMap<String, TaskNode>, id: &str) -> Option<&'a TaskNode> {
    let mut n = nodes.get(id)?;
    let mut seen = HashSet::new();
    while let Some(up) = n.task.parent_id.as_ref().and_then(|p| nodes.get(p)) {
        if !seen.insert(n.task.id.as_str()) {
            break;
        }
        n = up;
    }
    Some(n)
}

impl Leaders {
    /// Its merge conflict just went back to a worker. A leader that handed the task over again took
    /// it from that worker, and the conflict stayed (exploratory D14).
    pub(super) fn has_conflict(&self, task_id: &str) -> Result<bool, CaptainError> {
        let mark = format!("note: {CONFLICT_NOTE}");
        let logged = logged(&self.store, task_id)?;
        Ok(logged.last().is_some_and(|l| l.starts_with(&mark)))
    }

    /// Someone set a task back to todo. Finished before: that its subtasks are done is no news, so
    /// it is not verified again before anything changed in it. Paused or cancelled, also in the
    /// middle of its check: it is handed over again.
    fn taken_up(
        &self,
        task_id: &str,
        was: Option<&str>,
        is_root: bool,
    ) -> Result<(), CaptainError> {
        let again = match was {
            Some("blocked") => true,
            // Done before it was cancelled, it is as finished as one reopened from done.
            Some("cancelled") => self.store.query(|c| c.news_since_last_status(task_id))?,
            Some("done") => false,
            _ => return Ok(()),
        };
        if again {
            self.lock().told_done.remove(task_id);
        } else if is_root {
            self.lock().told_done.insert(task_id.to_owned());
        }
        Ok(())
    }

    /// Work that came under `parent` reopened what was done from there up, and no pass saw it open:
    /// all of that is to be checked again.
    fn checked_no_more(&self, nodes: &HashMap<String, TaskNode>, parent: Option<&str>) {
        let mut up = parent;
        let mut told = self.lock();
        while let Some(n) = up.and_then(|id| nodes.get(id)) {
            told.told_done.remove(&n.task.id);
            up = n.task.parent_id.as_deref();
        }
    }

    /// An open task that was moved can be finished before the next pass, and then nobody handed the
    /// part it came to over again (exploratory test, 12/26).
    fn moved_in(&self, nodes: &HashMap<String, TaskNode>, e: &Value) {
        let after = |key: &str| e["payload"]["after"][key].as_str();
        if e["type"] == "task.moved" && !matches!(after("intent"), Some("done" | "cancelled")) {
            self.checked_no_more(nodes, after("parentId"));
        }
    }

    /// A subtask that was reopened can be done again before the next pass as well: the person changed
    /// one more thing in it. What was finished above stood at "todo" then, and its new commits were
    /// neither checked nor delivered (random test, 12/29).
    fn opened_below(&self, nodes: &HashMap<String, TaskNode>, events: &[Arc<Value>]) {
        for e in events.iter().filter(|e| e["type"] == "task.updated") {
            let over = |side: &str| {
                let intent = e["payload"][side]["intent"].as_str();
                intent.map(|i| matches!(i, "done" | "cancelled"))
            };
            if (over("before"), over("after")) == (Some(true), Some(false)) {
                let id = e["entityId"].as_str().unwrap_or_default();
                let parent = nodes.get(id).and_then(|n| n.task.parent_id.as_deref());
                self.checked_no_more(nodes, parent);
            }
        }
    }

    /// The trees `events` are about; `None` when a leader has nothing to hear from them.
    fn concerned(&self, events: &[Arc<Value>]) -> Result<Option<TaskNodes>, CaptainError> {
        let mut ids: Vec<String> = Vec::new();
        for e in events {
            let id = e["entityId"].as_str().unwrap_or_default();
            match e["type"].as_str() {
                Some("task.updated") => ids.push(id.to_owned()),
                Some("task.moved") => {
                    let to = e["payload"]["after"]["parentId"].as_str();
                    ids.extend(to.map(str::to_owned));
                }
                Some("run.ended") => {
                    // One that is gone is an error only where it is used.
                    let run = self.store.query(|c| c.run_get(id));
                    ids.extend(run.ok().and_then(|r| r.run.task_id));
                }
                _ => {}
            }
        }
        if ids.is_empty() {
            return Ok(None);
        }
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        self.store.query(|c| c.task_nodes_around(&ids)).map(Some)
    }

    /// Collect what a leader should hear about; sent on the next pass, one message per leader.
    pub fn observe(&self, events: &[Arc<Value>]) -> Result<(), CaptainError> {
        let Some(nodes) = self.concerned(events)? else {
            return Ok(());
        };
        let root_of = |id: &str| root_of(&nodes, id);
        let intent_of = |e: &Value, side: &str| {
            e.get("payload")
                .and_then(|p| p.get(side))
                .and_then(|s| s.get("intent"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        for e in events {
            let kind = e.get("type").and_then(Value::as_str).unwrap_or_default();
            let actor = e.get("actor").and_then(Value::as_str).unwrap_or_default();
            let entity_id = e
                .get("entityId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // The daemon's own state changes count too (a task it sets to verify or done after a
            // PASS): on the Mac mini (12/17) a leader never heard that a middle task went to verify.
            let moved = kind == "task.updated" && intent_of(e, "before") != intent_of(e, "after");
            if actor == "system" && kind != "run.ended" && !moved {
                continue;
            }
            self.moved_in(&nodes, e);
            if kind == "task.updated" {
                let Some(intent) = intent_of(e, "after") else {
                    continue;
                };
                let (Some(task), Some(root)) = (nodes.get(entity_id), root_of(entity_id)) else {
                    continue;
                };
                let is_root = task.task.id == root.task.id;
                if intent == "todo" && actor != "system" {
                    self.taken_up(entity_id, intent_of(e, "before").as_deref(), is_root)?;
                }
                if is_root {
                    continue;
                }
                // It held nothing above it open while it was a draft (core: `finished_draft`).
                if intent == "done" && task.task.phase == TaskPhase::Draft {
                    self.checked_no_more(&nodes, task.task.parent_id.as_deref());
                }
                if root
                    .task
                    .leader_run_id
                    .as_ref()
                    .is_some_and(|l| actor == format!("run:{l}"))
                {
                    continue;
                }
                let before = intent_of(e, "before");
                let more = self.about_move(entity_id, before.as_deref(), &intent, actor)?;
                let line = format!(
                    "Subtask {} \"{}\" is now {intent}.{more}",
                    short_id(&task.task.id),
                    task.task.title
                );
                // Its verifier starts by itself, and the leader hears the result.
                let wakes = intent != "verify" || self.verify.is_none();
                self.keep(&root.task.id, News { line, wakes });
            } else if kind == "run.ended" {
                let run = self.store.query(|c| c.run_get(entity_id))?.run;
                // A run the daemon started again at once (trust dialog) did not stop the worker's
                // work.
                let Some(task_id) = run.task_id.as_deref() else {
                    continue;
                };
                if run.role != RunRole::Worker || ended_for_restart(&run) {
                    continue;
                }
                let (Some(task), Some(root)) = (nodes.get(task_id), root_of(task_id)) else {
                    continue;
                };
                if task.task.id == root.task.id {
                    continue;
                }
                // Read as an accident, the leader started it again after 15 s (real Claude, 12/25).
                let by_person = self.rt.run_control().stopped_by_person(&run.id);
                let by = if by_person {
                    " The person stopped it themselves: do not start it again, and give its work to no other agent, until they say so. The rest of the tree goes on."
                } else {
                    ""
                };
                let line = format!(
                    "Worker {} on \"{}\" stopped ({}); the task is {}.{by}",
                    short_id(&run.id),
                    task.task.title,
                    run.state.as_str(),
                    task.task.intent.as_str()
                );
                let wakes = by_person || !self.work_is_over(task.task.intent);
                self.keep(&root.task.id, News { line, wakes });
            }
        }
        // Last: with it those above were reopened, which alone is no news (`taken_up`).
        self.opened_below(&nodes, events);
        Ok(())
    }
}
