//! A leaf split while its worker runs (live-tree black-box, 12/21). Luke 12/21: it depends on how
//! much the worker has done. Little (under [`KEEP_LINES`] changed lines in its worktree): stop it,
//! its subtasks take over. More: let it go on beside its subtasks. Either way the subtasks start
//! at once. Decided once per worker run.

use std::collections::HashMap;
use std::path::Path;

use captain_core::domains::tasks::in_another_repo;
use captain_core::{Core, RunListParams, RunRecord, RunRole, RunState, Task, TaskIntent, TaskNode};
use captain_protocol::CaptainError;

use crate::domains::git::worktrees::Worktrees;
use crate::run_control::StopOptions;

use super::handover_told::has_open_question;
use super::leaders::{alive, finished};
use super::{Leaders, Scheduler};

/// Changed lines (added + removed, uncommitted and new files included) from which a worker's
/// work on a split task is kept going.
pub const KEEP_LINES: i64 = 20;

/// (task, run) for each split task whose own worker is still on it: a live worker run, task not
/// handed over yet, and children now. One in another repository takes none of its work away.
pub(super) fn split_while_working(
    nodes: &HashMap<String, TaskNode>,
    active: &[RunRecord],
) -> Vec<(String, String)> {
    active
        .iter()
        .filter(|r| r.run.role == RunRole::Worker && r.run.trial_id.is_none())
        .filter_map(|r| Some((r.run.task_id.clone()?, r.run.id.clone())))
        .filter(|(id, _)| nodes.get(id).is_some_and(|n| split(nodes, &n.task)))
        .collect()
}

/// Not handed over yet, and with open subtasks that do its work.
fn split(nodes: &HashMap<String, TaskNode>, task: &Task) -> bool {
    matches!(task.intent, TaskIntent::Todo | TaskIntent::Blocked)
        && nodes.values().any(|n| {
            n.task.parent_id.as_deref() == Some(task.id.as_str())
                && n.task.archived_at.is_none()
                && !in_another_repo(&n.task)
                && !finished(n.task.intent)
        })
}

/// (task, run) for each split task whose own worker, `run`, has ended without ever handing it over:
/// stopped here just now, by the person, or with the daemon.
fn split_after_its_worker(c: &Core) -> captain_core::Result<Vec<(String, String)>> {
    let nodes = c.task_nodes_live()?;
    let mut found = Vec::new();
    for n in nodes.values().filter(|n| split(&nodes, &n.task)) {
        let of = RunListParams {
            task_id: Some(n.task.id.clone()),
            limit: Some(200),
            ..RunListParams::default()
        };
        let runs = c.run_list(&of)?.items;
        let mut own = runs
            .iter()
            .filter(|r| r.role == RunRole::Worker && r.trial_id.is_none())
            .peekable();
        let Some(newest) = own.peek().map(|r| r.id.clone()) else {
            continue;
        };
        if own.all(|r| !alive(r)) && c.verdict_list(&n.task.id)?.is_empty() {
            found.push((n.task.id.clone(), newest));
        }
    }
    Ok(found)
}

/// Lines its worker changed, or None when there is no worktree to look at (a no-repo task).
async fn changed_lines(sched: &Scheduler, wt: &Worktrees, task: &str) -> Option<i64> {
    let rec = sched
        .store
        .query(|c| c.worktree_for_task(task))
        .ok()
        .flatten()?;
    if rec.removed_at.is_some() || !Path::new(&rec.path).exists() {
        return None;
    }
    let base = wt.own_base(&rec).await.ok()?;
    let (_, ins, del) = wt.diff_size(Path::new(&rec.path), &base).await;
    Some(ins + del)
}

impl Scheduler {
    /// Decide, once, for each task split while its worker runs.
    pub(super) async fn settle_splits(&self) {
        let found = self.store.query(|c| {
            let nodes = c.task_nodes_live()?;
            Ok(split_while_working(&nodes, &c.runs_active()?))
        });
        let found = match found {
            Ok(f) => f,
            Err(err) => {
                tracing::warn!(error = %err, "could not look for split tasks");
                return;
            }
        };
        for (task, run) in found {
            if !self.lock().split_seen.insert(run.clone()) {
                continue;
            }
            let Some(wt) = &self.worktrees else { continue };
            // Without a worktree there is nothing to measure: keep the work going.
            let Some(lines) = changed_lines(self, wt, &task).await else {
                continue;
            };
            if lines >= KEEP_LINES {
                tracing::info!(task, run, lines, "split: worker kept beside its subtasks");
                continue;
            }
            // Its job moved to the subtasks: not a failure.
            let opts = StopOptions {
                finished: true,
                ..StopOptions::default()
            };
            match self.rt.run_control().stop_run(&run, opts).await {
                Ok(_) => {
                    tracing::info!(
                        task,
                        run,
                        lines,
                        "split: worker stopped, subtasks take over"
                    );
                    // Now: a stop takes seconds, and by then the subtasks may all be done.
                    self.keep_left(&task, &run).await;
                }
                Err(err) => {
                    tracing::warn!(task, run, error = %err, "split: could not stop the worker");
                }
            }
        }
        self.keep_all_left().await;
    }

    /// The same for workers that ended by themselves or that somebody else stopped.
    async fn keep_all_left(&self) {
        let found = match self.store.query(split_after_its_worker) {
            Ok(f) => f,
            Err(err) => {
                tracing::warn!(error = %err, "could not look for split tasks");
                return;
            }
        };
        for (task, run) in found {
            self.keep_left(&task, &run).await;
        }
    }

    /// Before the subtasks start: what the worker had not committed goes on its branch, once per run.
    async fn keep_left(&self, task: &str, run: &str) {
        let Some(wt) = &self.worktrees else { return };
        if !self.lock().split_seen.insert(format!("left {run}")) {
            return;
        }
        match wt.commit_left(task).await {
            Ok(files) if files.is_empty() => {}
            Ok(files) => tracing::info!(task, run, ?files, "split: unfinished work committed"),
            Err(err) => {
                tracing::warn!(task, run, error = %err, "split: could not commit what was left");
            }
        }
    }
}

impl Leaders {
    /// Whether one worker does `root` and all that is open under it is in other repositories: it
    /// goes on by itself, and there is nothing for a leader to split or to merge.
    pub(super) fn led_by_its_worker(
        &self,
        root: &Task,
        kids: &[TaskNode],
    ) -> Result<bool, CaptainError> {
        let mut open = kids.iter().filter(|n| !finished(n.task.intent));
        Ok(open.all(|n| in_another_repo(&n.task))
            && self
                .runs_of(&root.id)?
                .iter()
                .any(|r| r.role == RunRole::Worker && r.trial_id.is_none()))
    }

    /// Whether a task whose subtasks are all finished is left to a worker of its own, which hands it
    /// over itself: one resolving a merge conflict (D14), or one kept here that is still at work.
    /// Not one that ended its turn while subtasks were open: its hand-over was held back or never
    /// asked for, it does not come again, and the task was never checked (12/23). Nor one that had
    /// handed over when a subtask came that is gone again: no check for good (random walk, 12/31).
    pub(super) fn worker_hands_over(&self, task_id: &str) -> Result<bool, CaptainError> {
        let rc = self.rt.run_control();
        for r in self.runs_of(task_id)? {
            if r.role != RunRole::Worker || !alive(&r) {
                continue;
            }
            let through = r.state == RunState::Idle
                && !rc.has_background_work(&r.id)
                && self.store.query(|c| {
                    let through = c.subtask_ended_since_idle(task_id, &r.id)?
                        || c.opened_by_work_that_left(task_id)?;
                    Ok(through && !has_open_question(c, &r, task_id)?)
                })?;
            if !through {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use serde_json::json;

    use super::super::{Leaders, Scheduler, SchedulerConfig};
    use crate::testkit::Harness;
    use captain_core::{RunRole, TaskIntent};

    async fn create(h: &Harness, title: &str, parent: Option<&str>) -> String {
        let mut p = json!({"title": title, "brief": "b", "acceptance": "a"});
        if let Some(parent) = parent {
            p["parentId"] = json!(parent);
        }
        h.ok("task.create", p).await["task"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[tokio::test]
    async fn subtasks_of_a_task_still_worked_on_start_at_once() {
        let h = Harness::new(true).await;
        let root = create(&h, "root", None).await;
        let a = create(&h, "a", Some(&root)).await;
        h.agent(RunRole::Worker, Some(&a));
        let a1 = create(&h, "a1", Some(&a)).await;
        let s = Scheduler::new(
            Arc::clone(&h.rt),
            Arc::clone(&h.store),
            Arc::new(Leaders::new(Arc::clone(&h.rt), Arc::clone(&h.store), None)),
            None,
            SchedulerConfig {
                enabled: true,
                max_workers: 3,
                settle: Duration::from_millis(10),
            },
        );
        let picked: Vec<String> = s.pick().unwrap().into_iter().map(|n| n.task.id).collect();
        assert!(picked.contains(&a1));
        let nodes = h.store.query(captain_core::Core::task_nodes).unwrap();
        let active = h.store.query(captain_core::Core::runs_active).unwrap();
        let found = super::split_while_working(&nodes, &active);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, a);
        // D14: with its subtasks finished, the worker is there for a merge conflict.
        crate::testkit::set_intent(&h.store, &a1, TaskIntent::Done);
        let nodes = h.store.query(captain_core::Core::task_nodes).unwrap();
        assert!(super::split_while_working(&nodes, &active).is_empty());
        crate::testkit::set_intent(&h.store, &a1, TaskIntent::Todo);
        // No worktree to measure: the worker is kept, and the decision is made once.
        s.settle_splits().await;
        assert!(s.lock().split_seen.contains(&found[0].1));
    }
    fn to(h: &Harness, run: &str, state: &str) {
        let p = serde_json::from_value(
            json!({"id": run, "to": state, "confidence": "certain", "signal": "test"}),
        )
        .unwrap();
        h.store
            .command_as("system", |c, ctx| c.run_transition(ctx, &p))
            .unwrap();
    }

    #[tokio::test]
    async fn a_worker_whose_check_was_dropped_for_a_subtask_that_left_is_through() {
        let h = Harness::new(true).await;
        let a = create(&h, "a", None).await;
        let run = h.agent(RunRole::Worker, Some(&a)).run.unwrap().id;
        let leaders = Leaders::new(Arc::clone(&h.rt), Arc::clone(&h.store), None);
        to(&h, &run, "idle");
        crate::testkit::set_intent(&h.store, &a, TaskIntent::Verify);
        let more = create(&h, "more", Some(&a)).await;
        assert!(leaders.worker_hands_over(&a).unwrap());
        h.ok("task.delete", json!({"id": more})).await;
        assert!(!leaders.worker_hands_over(&a).unwrap());
        to(&h, &run, "working");
        assert!(leaders.worker_hands_over(&a).unwrap(), "at work again");
    }

    /// The same for a subtask, whose leader is there and heard nothing.
    #[tokio::test]
    async fn a_subtask_whose_check_was_dropped_for_one_that_left_is_checked_again() {
        let h = Harness::new(true).await;
        let root = create(&h, "root", None).await;
        let a = create(&h, "a", Some(&root)).await;
        create(&h, "b", Some(&root)).await;
        h.agent(RunRole::Leader, Some(&root));
        let run = h.agent(RunRole::Worker, Some(&a)).run.unwrap().id;
        to(&h, &run, "idle");
        let verify = Some(Arc::clone(&h.domains.verify));
        let leaders = Leaders::new(Arc::clone(&h.rt), Arc::clone(&h.store), verify);
        let intent = || h.store.query(|c| c.task_row(&a)).unwrap().intent;
        leaders.pass().await.unwrap();
        assert_eq!(intent(), TaskIntent::Todo, "its worker's to hand over");
        crate::testkit::set_intent(&h.store, &a, TaskIntent::Verify);
        let more = create(&h, "more", Some(&a)).await;
        h.ok("task.delete", json!({"id": more})).await;
        assert_eq!(intent(), TaskIntent::Todo);
        leaders.pass().await.unwrap();
        crate::testkit::settle().await;
        assert_ne!(intent(), TaskIntent::Todo);
    }

    /// 12/23: a worker kept beside its subtasks had handed over early and sat idle; the task was
    /// left to it for good.
    #[tokio::test]
    async fn a_kept_worker_holds_the_check_only_while_it_will_hand_over() {
        let h = Harness::new(true).await;
        let root = create(&h, "root", None).await;
        let a = create(&h, "a", Some(&root)).await;
        let run = h.agent(RunRole::Worker, Some(&a)).run.unwrap().id;
        let a1 = create(&h, "a1", Some(&a)).await;
        let leaders = Leaders::new(Arc::clone(&h.rt), Arc::clone(&h.store), None);
        let done = |id: &str| crate::testkit::set_intent(&h.store, id, TaskIntent::Done);
        done(&a1);
        assert!(leaders.worker_hands_over(&a).unwrap(), "still at work");
        to(&h, &run, "idle");
        assert!(
            leaders.worker_hands_over(&a).unwrap(),
            "its turn ended after the subtask (D14): it is reminded"
        );
        let a2 = create(&h, "a2", Some(&a)).await;
        done(&a2);
        assert!(
            !leaders.worker_hands_over(&a).unwrap(),
            "idle before it ended"
        );

        let ask = json!({"body": "Which one?", "taskId": a, "runId": run, "kind": "question"});
        let p = serde_json::from_value(ask).unwrap();
        h.store
            .command_as(&format!("run:{run}"), |c, ctx| c.ask_create(ctx, &p))
            .unwrap();
        assert!(
            leaders.worker_hands_over(&a).unwrap(),
            "it waits for an answer"
        );
    }
}
