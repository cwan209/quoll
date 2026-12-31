//! A tree no leader is at work on: what is left of it once its subtasks are done is a check, which
//! needs no leader. It had none when its last subtask finished during an archive (D16, V4), when
//! that subtask was moved under a task nobody had led (V3), or when its leader was stopped.

use std::collections::HashMap;

use captain_core::{Core, Event, ReadEventsParams, TaskIntent, TaskNode, TaskPhase};
use captain_protocol::CaptainError;

use super::Leaders;
use super::leaders::finished;

/// A finished task that was opened again: when, by which work under it, and the status it got after
/// that, if any.
struct Opened {
    at: String,
    by: Option<String>,
    since: Option<String>,
}

impl Leaders {
    /// Whether one worker's task put under the finished `root`, or under a finished part of it, is
    /// all there is to do in it: a check or a small thing about what was made (Luke, 12/31). There
    /// is nothing to split, to put in order or to merge by hand, and a leader costs more than such
    /// work. One that gets stuck, or a second one beside it, brings the leader.
    ///
    /// Nor does a finished part that is worked on again, where nothing was built on it: its brief
    /// says what is wanted and its worker goes on. A leader that had to read the whole tree again
    /// for a line in one page cost more than the line (real Claude, 12/31).
    pub(super) fn is_one_more(
        &self,
        root: &TaskNode,
        below: &[TaskNode],
    ) -> Result<bool, CaptainError> {
        // Without checks that begin by themselves the leader hands the tree over.
        if self.verify.is_none() {
            return Ok(false);
        }
        // It was the work itself that opened the finished one again, in one step with it.
        let Some(Opened {
            at, since: None, ..
        }) = self.opened_again(&root.task.id)?
        else {
            return Ok(false);
        };
        let leaf = |n: &&TaskNode| n.child_count == 0;
        let mut one = below.iter().filter(leaf).find(|n| n.task.created_at == at);
        if one.is_none() {
            for n in below.iter().filter(leaf) {
                if self.opened_alone(&n.task.id, &at)? {
                    one = Some(n);
                    break;
                }
            }
        }
        let Some(one) = one else {
            return Ok(false);
        };
        for n in below.iter().filter(|n| !finished(n.task.intent)) {
            let id = n.task.id.as_str();
            let goes_on = if id == one.task.id {
                matches!(n.task.intent, TaskIntent::Todo | TaskIntent::Verify)
            } else {
                // Nothing came of it since but its check, which this very pass may have begun. One
                // that failed needs somebody to say what is to be done. The work itself may have
                // been moved to another part of the tree meanwhile.
                self.opened_again(id)?.is_some_and(|o| {
                    let on_its_way = |i: &str| ["verify", "done"].contains(&i);
                    o.by.as_ref() == Some(&one.task.id)
                        && o.at == at
                        && o.since.as_deref().is_none_or(on_its_way)
                })
            };
            if !goes_on {
                return Ok(false);
            }
        }
        Ok(below.iter().any(|n| !finished(n.task.intent)))
    }

    /// Whether the finished task was opened again at `at` and nothing was built on it: only a leader
    /// can tell whether what was still fits (`leaders/reopened.rs`).
    fn opened_alone(&self, id: &str, at: &str) -> Result<bool, CaptainError> {
        if self
            .opened_again(id)?
            .is_none_or(|o| o.at != at || o.by.is_some())
        {
            return Ok(false);
        }
        self.store.query(|c| {
            for b in c.task_get(id)?.blocks {
                if c.task_get(&b)?.task.task.intent != TaskIntent::Cancelled {
                    return Ok(false);
                }
            }
            Ok(true)
        })
    }

    /// The last time that the finished task was opened again.
    fn opened_again(&self, id: &str) -> Result<Option<Opened>, CaptainError> {
        let mut events = self.store.query(|c| {
            c.read_events(&ReadEventsParams {
                since: 0,
                limit: Some(10_000),
                entity: Some("task".into()),
                entity_id: Some(id.to_owned()),
                ..ReadEventsParams::default()
            })
        })?;
        let of = |e: &Event, when: &str| e.payload.get(when).and_then(|t| t.get("intent")).cloned();
        events.retain(|e| e.kind == "task.updated" && of(e, "before") != of(e, "after"));
        let is_opening = |e: &Event| of(e, "before").is_some_and(|i| i == "done");
        let Some(i) = events.iter().rposition(is_opening) else {
            return Ok(None);
        };
        let last = events[i + 1..].last().and_then(|e| of(e, "after"));
        Ok(Some(Opened {
            at: events[i].ts.clone(),
            by: (events[i].payload.get("by"))
                .and_then(|b| b.as_str())
                .map(str::to_owned),
            since: last.and_then(|i| i.as_str().map(str::to_owned)),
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

    /// The follow-up on a PR goes under the part that opened it (Luke, 12/31).
    #[tokio::test]
    async fn one_more_under_a_finished_part_starts_no_leader() {
        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Refactor"})).id;
        let part = create(&h.store, json!({"title": "Split", "parentId": root})).id;
        let other = create(&h.store, json!({"title": "Move", "parentId": root})).id;
        for id in [&part, &other, &root] {
            set_intent(&h.store, id, TaskIntent::Done);
        }
        h.rt.clock.advance(60_000);
        let one = create(&h.store, json!({"title": "Walkthrough", "parentId": part})).id;
        let s = scheduler(&h);
        s.pass().await;
        settle().await;
        assert_eq!(leaders(&h), 0);
        set_intent(&h.store, &one, TaskIntent::Done);
        h.rt.clock.advance(1_000);
        set_intent(&h.store, &part, TaskIntent::Verify);
        s.pass().await;
        assert_eq!(leaders(&h), 0, "the part is being checked");
        set_intent(&h.store, &part, TaskIntent::Todo);
        s.pass().await;
        assert_eq!(leaders(&h), 1, "its check failed");
    }

    #[tokio::test]
    async fn two_more_start_a_leader() {
        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Export"})).id;
        set_intent(&h.store, &root, TaskIntent::Done);
        h.rt.clock.advance(60_000);
        for title in ["Header", "Date"] {
            create(&h.store, json!({"title": title, "parentId": root}));
        }
        scheduler(&h).pass().await;
        assert_eq!(leaders(&h), 1);
    }

    /// The person wanted one more line on a page that a finished part had made (real Claude, 12/31).
    #[tokio::test]
    async fn a_finished_part_opened_again_needs_a_leader_only_where_others_built_on_it() {
        for built_on in [false, true] {
            let h = Harness::new(true).await;
            let root = create(&h.store, json!({"title": "Export"})).id;
            let part = create(&h.store, json!({"title": "Part", "parentId": root})).id;
            let next = create(&h.store, json!({"title": "Next", "parentId": root})).id;
            if built_on {
                h.ok("task.addDep", json!({"blockedId": next, "blockerId": part}))
                    .await;
            }
            for id in [&part, &next, &root] {
                set_intent(&h.store, id, TaskIntent::Done);
            }
            h.rt.clock.advance(60_000);
            set_intent(&h.store, &part, TaskIntent::Todo);
            let s = scheduler(&h);
            s.pass().await;
            assert_eq!(leaders(&h), usize::from(built_on));
            // Stuck, it needs somebody who can change the tree.
            set_intent(&h.store, &part, TaskIntent::Blocked);
            s.pass().await;
            assert_eq!(leaders(&h), 1);
        }
    }

    /// Quoll's new task went under the finished part that it is about; the chat put it beside that part
    /// instead, and 13 s later the leader was at work (real Claude, 12/31).
    #[tokio::test]
    async fn one_more_that_is_moved_out_of_the_finished_part_starts_no_leader() {
        let h = Harness::new(true).await;
        let root = create(&h.store, json!({"title": "Sign in"})).id;
        let part = create(&h.store, json!({"title": "Filter", "parentId": root})).id;
        for id in [&part, &root] {
            set_intent(&h.store, id, TaskIntent::Done);
        }
        h.rt.clock.advance(60_000);
        let one = create(&h.store, json!({"title": "Remember", "parentId": part})).id;
        h.rt.clock.advance(8_000);
        let p = json!({"id": one, "newParentId": root, "expectVersion": 0});
        h.ok("task.move", p).await;
        let s = scheduler(&h);
        for _ in 0..3 {
            s.pass().await;
            settle().await;
        }
        assert_eq!(leaders(&h), 0);
    }
}
