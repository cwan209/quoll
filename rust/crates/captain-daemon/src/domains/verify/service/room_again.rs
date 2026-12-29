//! A check that failed because the computer had no room for another program or open file, or no
//! network. It passes when something else ends, so the check is tried again by itself, as a start and
//! a delivery are: a shortage of a few seconds left a card on each task that was handed over in it
//! (exploratory 215, 12/29).

use std::sync::Arc;
use std::time::{Duration, Instant};

use captain_core::{Task, TaskIntent};
use captain_protocol::CaptainError;

use super::Verify;
use crate::domains::git::ship::{PAUSES, is_no_room, is_offline};

/// A task whose check is to be tried again.
#[derive(Debug)]
pub(super) struct Waiting {
    /// The task as it was: once it moves on, somebody else has the next step.
    version: i64,
    tries: usize,
    at: Instant,
}

impl Verify {
    /// Whether a check that failed with `err` is tried again by itself. Not for good: after the last
    /// pause the person hears of it.
    pub(super) fn waits_for_room(self: &Arc<Self>, task: &Task, err: &CaptainError) -> bool {
        let why = &err.body.message;
        if !(is_no_room(why) || is_offline(why)) {
            return false;
        }
        let now = Instant::now();
        let pause = {
            let mut st = self.lock();
            // Counted on when it starts and fails later: a verifier each time costs money.
            let before = st.room.get(&task.id).filter(|w| w.version == task.version);
            if before.is_some_and(|w| w.at > now) {
                return true;
            }
            let tries = before.map_or(0, |w| w.tries);
            let Some(pause) = PAUSES.get(tries).copied() else {
                return false;
            };
            let next = Waiting {
                version: task.version,
                tries: tries + 1,
                at: now + pause,
            };
            st.room.insert(task.id.clone(), next);
            pause
        };
        tracing::warn!(task = task.id, error = %err, ?pause, "a check could not be made for now; trying again");
        if is_no_room(why) {
            self.rt.count_files("a check could not start");
        }
        self.check_after(task.clone(), pause);
        true
    }

    /// Whether the task's check is to be tried again a little later.
    #[must_use]
    pub fn check_is_due(&self, task: &str) -> bool {
        let now = Instant::now();
        self.lock().room.get(task).is_some_and(|w| w.at > now)
    }

    fn check_after(self: &Arc<Self>, task: Task, pause: Duration) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            tokio::select! {
                () = me.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(pause) => {}
            }
            let same = me.store.query(|c| c.task_get(&task.id)).is_ok_and(|t| {
                let t = t.task.task;
                t.version == task.version
                    && t.archived_at.is_none()
                    && matches!(t.intent, TaskIntent::Verify | TaskIntent::Todo)
            });
            if !same || me.is_checking(&task.id) {
                return;
            }
            if let Err(e) = me.verify_or_tell(&task.id, "room again").await {
                tracing::warn!(task = task.id, error = %e, "the check still cannot be made");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use captain_protocol::ErrorCode;

    use super::super::not_checked::Failed;
    use super::super::tests::{asks, task};
    use super::*;
    use crate::testkit::Harness;

    #[tokio::test]
    async fn a_computer_without_room_is_waited_for_before_there_is_a_card() {
        let h = Harness::with_vars(&[]).await;
        let id = task(&h).await;
        let v = &h.domains.verify;
        let fails = |why: &str| {
            v.not_checked(
                &id,
                Failed::ToStart,
                &CaptainError::new(ErrorCode::Internal, why),
            )
        };
        let full = "spawn git: Too many open files (os error 24)";
        for _ in PAUSES {
            assert!(fails(full));
            assert!(v.check_is_due(&id));
            // Another one that fails meanwhile is no further try.
            assert!(fails(full));
            assert_eq!(asks(&h, &id), vec![]);
            v.lock().room.get_mut(&id).unwrap().at = Instant::now();
        }
        assert!(fails(full));
        assert_eq!(asks(&h, &id).len(), 1);
    }

    #[tokio::test]
    async fn any_other_reason_is_a_card_at_once() {
        let h = Harness::with_vars(&[]).await;
        let id = task(&h).await;
        let err = CaptainError::new(ErrorCode::Internal, "the branch is gone");
        assert!(h.domains.verify.not_checked(&id, Failed::ToStart, &err));
        assert!(!h.domains.verify.check_is_due(&id));
        assert_eq!(asks(&h, &id).len(), 1);
    }
}
