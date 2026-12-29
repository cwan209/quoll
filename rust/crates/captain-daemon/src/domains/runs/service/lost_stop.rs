//! A turn whose end no hook told. With no open file left on the computer the agent starts no hook:
//! its run read as working, nothing went on, and 15 min later a card sent the person to look
//! (Luke, 12/29). The agent's own status says when to look, its session log whether the turn ended.

use std::time::Duration;

use captain_adapters::RawSignal;
use captain_core::{AgentStatus, Run, RunState};

use super::Runs;

/// How long the hook may take, on a busy computer too.
const HOOK_S: f64 = 30.0;
/// Looks, each after twice the time of the one before: the log cannot be read either while the
/// computer has no open file left. Together they end when the reaper asks the person.
const LOOKS: u32 = 5;

fn waits_for_stop(run: &Run, status: AgentStatus) -> bool {
    run.state == RunState::Working && run.agent_status == Some(status)
}

impl Runs {
    /// The agent of `run_id` says that it is at rest.
    pub(super) fn await_stop(&self, run_id: &str, status: AgentStatus) {
        if !matches!(status, AgentStatus::Done | AgentStatus::Idle) {
            return;
        }
        let first = self.rt.config.seconds("CAPTAIN_LOST_STOP_SECONDS", HOOK_S);
        let mut wait = Duration::from_secs_f64(first);
        let (me, id) = (self.me.clone(), run_id.to_owned());
        let stop = self.rt.shutdown.clone();
        tokio::spawn(async move {
            for _ in 0..LOOKS {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
                wait *= 2;
                let Some(runs) = me.upgrade() else { return };
                let Ok(run) = runs.get(&id) else { return };
                if !waits_for_stop(&run, status) {
                    return;
                }
                // All of it: what still runs in the background may have started long ago.
                let (log, _) = runs.log_tail(&run, Some(0)).await;
                let id = id.clone();
                let look = tokio::task::spawn_blocking(move || {
                    // A hook may have come while the log was read.
                    let still = runs.get(&id).is_ok_and(|r| waits_for_stop(&r, status));
                    if still && !runs.ingest(&id, &RawSignal::Log(log), None).is_empty() {
                        tracing::warn!(run_id = id, "a turn ended and no hook said so");
                        runs.rt.count_files("an agent's hook did not run");
                        return true;
                    }
                    !still
                });
                if !matches!(look.await, Ok(false)) {
                    return;
                }
            }
        });
    }
}
