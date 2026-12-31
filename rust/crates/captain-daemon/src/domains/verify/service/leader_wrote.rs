//! The tree's leader edits and commits too, in the worktree its own task is checked in. A change it
//! made there while the check ran voided the verdict, the person got a card, and nothing checked
//! the task again (real Claude, 12/31). The change is the leader's, so the task is checked as it
//! stands once the leader's turn is over, and nobody is asked.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use captain_core::{Run, RunState};
use captain_protocol::CaptainError;

use super::not_checked::Failed;
use super::{Flight, Panel, Saved, TaskPlace, Verify};

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// A turn that long is stuck: the check must not wait for good.
const PATIENCE: Duration = Duration::from_secs(60 * 60);

const fn in_a_turn(run: &Run) -> bool {
    matches!(run.state, RunState::Working | RunState::WaitingPermission)
}

impl Verify {
    /// Checks the task anew when what moved is its own leader's work. Returns whether it does. The
    /// next check begins after that turn, so this goes round only as often as the leader goes on.
    pub(super) async fn leader_wrote(
        self: &Arc<Self>,
        task_id: &str,
        place: &TaskPlace,
        flight: &Panel,
        now: &str,
    ) -> Result<bool, CaptainError> {
        let leader = self.asks.leader_for(task_id)?;
        let Some(leader) = leader.filter(|l| l.task_id.as_deref() == Some(task_id)) else {
            return Ok(false);
        };
        if !in_a_turn(&leader) && !self.wrote_in_its_turn(&leader, place, flight, now).await {
            return Ok(false);
        }
        self.note(
            task_id,
            "The leader changed the work while it was being verified, so that check does not count; it is verified again once the leader's turn is over.",
        )?;
        if self.is_checking(task_id) {
            return Ok(true);
        }
        // Kept as a check under way: nothing starts another one meanwhile, and after a restart it
        // starts over.
        (self.lock().in_flight).insert(task_id.to_owned(), Flight::Commands(flight.since));
        let saved = Saved {
            models: flight.models.clone(),
            since: Some(flight.since),
            asked: true,
            ..Saved::default()
        };
        self.saved.set(task_id, saved);
        let (me, task) = (Arc::clone(self), task_id.to_owned());
        let (models, since) = (flight.models.clone(), flight.since);
        tokio::spawn(async move { me.after_the_leader(&task, &leader.id, models, since).await });
        Ok(true)
    }

    /// Whether the change was there when the leader's last turn ended. Files it left uncommitted
    /// could be the verifier's as well: those are undone and kept, as ever.
    async fn wrote_in_its_turn(
        &self,
        leader: &Run,
        place: &TaskPlace,
        flight: &Panel,
        now: &str,
    ) -> bool {
        let Some(ended) = self.last_turn_end(&leader.id, flight.seq) else {
            return false;
        };
        let TaskPlace::Git { path, .. } = place else {
            return true;
        };
        let moved = flight.before.lines().next() != now.lines().next();
        let committed = self.worktrees.committed_at(Path::new(path)).await;
        moved && committed.is_some_and(|at| at <= ended)
    }

    async fn after_the_leader(
        self: Arc<Self>,
        task_id: &str,
        leader: &str,
        models: Vec<String>,
        since: i64,
    ) {
        let begun = Instant::now();
        while begun.elapsed() < PATIENCE
            && (self.store.query(|c| c.run_get(leader))).is_ok_and(|r| in_a_turn(&r.run))
        {
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
        {
            let mut st = self.lock();
            // The task moved on meanwhile: whoever moved it dropped this check.
            if !matches!(st.in_flight.get(task_id), Some(Flight::Commands(s)) if *s == since) {
                return;
            }
            st.in_flight.remove(task_id);
        }
        self.about_to_check(task_id, "the leader's change");
        let models = (!models.is_empty()).then_some(models.as_slice());
        if let Err(err) = self.verify_since(task_id, None, models, since, true).await {
            tracing::error!(task = task_id, error = %err, "could not check a task again after its leader's change");
            self.not_checked(task_id, Failed::ToStart, &err);
        }
    }
}
