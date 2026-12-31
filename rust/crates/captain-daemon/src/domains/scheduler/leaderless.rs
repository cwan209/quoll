//! A tree no leader is at work on: what is left of it once its subtasks are done is a check, which
//! needs no leader. It had none when its last subtask finished during an archive (D16, V4), when
//! that subtask was moved under a task nobody had led (V3), or when its leader was stopped.

use std::collections::HashMap;

use captain_core::{Core, ReadEventsParams, TaskIntent, TaskNode, TaskPhase};
use captain_protocol::CaptainError;

use super::Leaders;
use super::leaders::finished;

impl Leaders {
    /// Whether one worker's task put under the finished `root` is all there is to do in it: a check
    /// or a small thing about what was made (Luke, 12/31). There is nothing to split, to put in order
    /// or to merge by hand, and a leader costs more than such work. One that gets stuck, or a second
    /// one beside it, brings the leader.
    pub(super) fn is_one_more(
        &self,
        root: &TaskNode,
        open: &[&TaskNode],
    ) -> Result<bool, CaptainError> {
        let [one] = open else {
            return Ok(false);
        };
        // Without checks that begin by themselves the leader hands the tree over.
        if self.verify.is_none()
            || one.child_count > 0
            || one.task.parent_id.as_deref() != Some(root.task.id.as_str())
            || !matches!(one.task.intent, TaskIntent::Todo | TaskIntent::Verify)
        {
            return Ok(false);
        }
        let last = self.store.query(|c| {
            let mut events = c.read_events(&ReadEventsParams {
                since: 0,
                limit: Some(10_000),
                entity: Some("task".into()),
                entity_id: Some(root.task.id.clone()),
                ..ReadEventsParams::default()
            })?;
            events.retain(|e| {
                let of = |when: &str| e.payload.get(when).and_then(|t| t.get("intent")).cloned();
                e.kind == "task.updated" && of("before") != of("after")
            });
            Ok(events.pop())
        })?;
        // It was the new task itself that opened the finished one again, in one step with it.
        Ok(last.is_some_and(|e| {
            let was = e.payload.get("before").and_then(|t| t.get("intent"));
            was.is_some_and(|i| i == "done") && e.ts == one.task.created_at
        }))
    }

    /// Hands every task of the tree to verification whose subtasks were all finished since its own
    /// status last changed. Not one that failed its check, or that the person took up again, with
    /// nothing new done in it.
    pub(super) async fn check_without_leader(
        &self,
        root: &TaskNode,
        below: &[TaskNode],
        kids: &HashMap<String, Vec<TaskNode>>,
    ) -> Result<(), CaptainError> {
        if self.verify.is_none() {
            return Ok(());
        }
        for n in below.iter().chain([root]) {
            let t = &n.task;
            let own = kids.get(&t.id).map_or(&[][..], Vec::as_slice);
            if !own.iter().all(|c| finished(c.task.intent)) {
                self.lock().told_done.remove(&t.id);
                continue;
            }
            // One without subtasks is its worker's, but for the one that was done and is open only
            // for a subtask that is gone.
            let news = |c: &Core| match own {
                [] => c.opened_by_work_that_left(&t.id),
                _ => c.news_since_last_status(&t.id),
            };
            if t.intent != TaskIntent::Todo
                || t.phase != TaskPhase::Approved
                || !self.store.query(news)?
                || self.worker_hands_over(&t.id)?
                || self.not_joined(own)?
            {
                continue;
            }
            // Once: a hand-over that could not be recorded is the stall card's to tell.
            if self.lock().told_done.insert(t.id.clone()) {
                self.hand_over(n, &root.task.id).await;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use captain_core::{RunRole, TaskIntent};
    use serde_json::json;

    use super::super::{Leaders, Scheduler, SchedulerConfig};
    use crate::testkit::{Harness, RunCall, create, set_intent, settle};

    fn leaders(h: &Harness) -> usize {
        let calls = h.runs.calls().into_iter();
        calls
            .filter(|c| matches!(c, RunCall::Start(r) if r.role == RunRole::Leader))
            .count()
    }

    fn scheduler(h: &Harness) -> Arc<Scheduler> {
        let verify = Some(Arc::clone(&h.domains.verify));
        Scheduler::new(
            Arc::clone(&h.rt),
            Arc::clone(&h.store),
            Arc::new(Leaders::new(
                Arc::clone(&h.rt),
                Arc::clone(&h.store),
                verify,
            )),
            None,
            SchedulerConfig {
                enabled: true,
                max_workers: 3,
                settle: Duration::from_millis(10),
            },
        )
    }

    #[tokio::test]
    async fn one_more_task_under_a_finished_one_starts_no_leader() {
        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Export"})).id;
        set_intent(&h.store, &root, TaskIntent::Done);
        h.rt.clock.advance(60_000);
        let more = |title: &str| {
            let p = json!({"title": title, "parentId": root, "phase": "approved"});
            create(&h.store, p).id
        };
        let one = more("Walkthrough");
        let s = scheduler(&h);
        s.pass().await;
        settle().await;
        let calls = h.runs.calls().into_iter();
        let started: Vec<_> = calls
            .filter_map(|c| match c {
                RunCall::Start(r) => Some((r.role, r.task_id)),
                _ => None,
            })
            .collect();
        assert_eq!(started, [(RunRole::Worker, Some(one.clone()))]);
        // Stuck, it needs somebody who can change the tree.
        set_intent(&h.store, &one, TaskIntent::Blocked);
        s.pass().await;
        assert_eq!(leaders(&h), 1);
    }

    #[tokio::test]
    async fn two_more_or_one_opened_again_start_a_leader() {
        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Export"})).id;
        set_intent(&h.store, &root, TaskIntent::Done);
        h.rt.clock.advance(60_000);
        for title in ["Header", "Date"] {
            create(&h.store, json!({"title": title, "parentId": root}));
        }
        scheduler(&h).pass().await;
        assert_eq!(leaders(&h), 1);

        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Export"})).id;
        let part = create(&h.store, json!({"title": "Part", "parentId": root})).id;
        set_intent(&h.store, &part, TaskIntent::Done);
        set_intent(&h.store, &root, TaskIntent::Done);
        h.rt.clock.advance(60_000);
        set_intent(&h.store, &part, TaskIntent::Todo);
        scheduler(&h).pass().await;
        assert_eq!(leaders(&h), 1, "others may have built on it");
    }
}
