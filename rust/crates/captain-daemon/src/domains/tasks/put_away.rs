//! Cancelled main tasks go to the archive by themselves (Luke 12/28: they stayed in the list until
//! someone archived each one by hand). It is the archive the person can do: what was not committed
//! is kept, and the Archive page brings the task back. One that was brought back stays.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use captain_core::Task;
use captain_protocol::CaptainError;
use serde_json::{Value, json};

use super::{ArchiveParams, Tasks};
use crate::caller::Caller;
use crate::clock::iso_from_ms;
use crate::domain::{Call, CallOptions};

/// Between the cancel and the archive: a wrong click is taken back where it was made.
const AFTER: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(15);
/// The app says every 30 s that the person has the task open (`app/on_screen.rs`).
const ON_SCREEN: Duration = Duration::from_secs(75);
/// Work that could not be kept stays where it is, and asking git again at once finds the same.
const AGAIN: Duration = Duration::from_secs(60 * 60);

/// Tasks to leave alone for now, and until when. The time stands still while the computer sleeps,
/// so a page that was open before is still open after it.
pub(super) type Leave = Mutex<HashMap<String, Instant>>;

impl Tasks {
    /// The person has this task open. The page would close under them if it went.
    pub(super) fn on_screen(&self, id: &str) -> Result<Value, CaptainError> {
        let Task { id, .. } = self.store.query(|c| c.task_row(id))?;
        self.leave(id, ON_SCREEN);
        Ok(json!({}))
    }

    fn leave(&self, id: String, time: Duration) {
        let now = Instant::now();
        let mut leave = self.leave.lock().unwrap_or_else(PoisonError::into_inner);
        leave.retain(|_, until| *until > now);
        leave.insert(id, now + time);
    }

    fn is_left(&self, id: &str) -> bool {
        let leave = self.leave.lock().unwrap_or_else(PoisonError::into_inner);
        leave.get(id).is_some_and(|until| *until > Instant::now())
    }

    pub(super) fn start_putting_away(self: &Arc<Self>) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            // An app that was open while the daemon restarted says first what is on its screen.
            let mut wait = AFTER;
            loop {
                tokio::select! {
                    () = me.rt.shutdown.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
                wait = LOOK;
                if let Err(e) = me.put_away_cancelled().await {
                    tracing::warn!(error = %e, "could not look for cancelled tasks to archive");
                }
            }
        });
    }

    pub(super) async fn put_away_cancelled(&self) -> Result<(), CaptainError> {
        let after = i64::try_from(AFTER.as_millis()).unwrap_or(i64::MAX);
        let until = iso_from_ms(self.rt.clock.now_ms() - after);
        for id in self.store.query(|c| c.cancelled_until(&until))? {
            if self.is_left(&id) {
                continue;
            }
            let p = ArchiveParams {
                id: id.clone(),
                force: None,
                stop_runs: None,
                cancelled_until: Some(until.clone()),
            };
            let call = Call {
                caller: Caller {
                    actor: "system".into(),
                    ..Caller::user()
                },
                opts: CallOptions::default(),
                cancel: self.rt.shutdown.child_token(),
                rt: Arc::clone(&self.rt),
            };
            match self.archive(p, &call).await {
                Ok(_) => tracing::info!(task_id = id, "archived a cancelled task"),
                Err(e) => {
                    tracing::warn!(task_id = id, error = %e, "cancelled task not archived");
                    self.leave(id, AGAIN);
                }
            }
        }
        Ok(())
    }
}
