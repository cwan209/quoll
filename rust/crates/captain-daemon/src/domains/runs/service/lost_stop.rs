//! A turn whose end no hook told. With no open file left on the computer the agent starts no hook:
//! its run read as working, nothing went on, and 15 min later a card sent the person to look
//! (Luke, 12/29). The agent's own status says when to look, its session log whether the turn ended.
//! One without a terminal, such as a verifier, prints the end of its turn.

use std::time::Duration;

use captain_adapters::RawSignal;
use captain_core::{AgentStatus, Run, RunState};
use serde_json::Value;

use super::Runs;

/// How long the hook may take, on a busy computer too.
const HOOK_S: f64 = 30.0;
/// Looks, each after twice the time of the one before: the log cannot be read either while the
/// computer has no open file left. Together they end when the reaper asks the person.
const LOOKS: u32 = 5;

/// Until everything that came with the printed end of a turn is taken in.
const PRINTED: Duration = Duration::from_millis(500);

/// What a run looked like when its turn seemed to be over.
#[derive(Debug, Clone)]
enum Then {
    /// What the agent said of itself.
    Said(AgentStatus),
    /// The last it was heard of, for one without a terminal to say it in.
    Heard(Option<String>),
}

fn waits_for_stop(run: &Run, then: &Then) -> bool {
    run.state == RunState::Working
        && match then {
            Then::Said(status) => run.agent_status == Some(*status),
            Then::Heard(at) => run.last_signal_at == *at,
        }
}

impl Runs {
    /// The agent of `run_id` says that it is at rest.
    pub(super) fn await_stop(&self, run_id: &str, status: AgentStatus) {
        if matches!(status, AgentStatus::Done | AgentStatus::Idle) {
            self.look_for_end(run_id, Some(Then::Said(status)), None);
        }
    }

    /// `line`: with it an agent without a terminal said that its turn is over. A check stood still
    /// for as long as nobody heard that its verifier had stopped without a verdict.
    pub(super) fn await_stop_printed(&self, run_id: &str, line: Value) {
        self.look_for_end(run_id, None, Some(line));
    }

    fn look_for_end(&self, run_id: &str, then: Option<Then>, printed: Option<Value>) {
        let first = self.rt.config.seconds("CAPTAIN_LOST_STOP_SECONDS", HOOK_S);
        let mut wait = Duration::from_secs_f64(first);
        let (me, id) = (self.me.clone(), run_id.to_owned());
        let stop = self.rt.shutdown.clone();
        tokio::spawn(async move {
            let then = if let Some(then) = then {
                then
            } else {
                tokio::time::sleep(PRINTED).await;
                let Some(Ok(run)) = me.upgrade().map(|runs| runs.get(&id)) else {
                    return;
                };
                Then::Heard(run.last_signal_at)
            };
            for _ in 0..LOOKS {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
                wait *= 2;
                let Some(runs) = me.upgrade() else { return };
                let Ok(run) = runs.get(&id) else { return };
                if !waits_for_stop(&run, &then) {
                    return;
                }
                // All of it: what still runs in the background may have started long ago.
                let (log, _) = runs.log_tail(&run, Some(0)).await;
                let (id, then, printed) = (id.clone(), then.clone(), printed.clone());
                let look = tokio::task::spawn_blocking(move || {
                    // A hook may have come while the log was read.
                    let still = runs.get(&id).is_ok_and(|r| waits_for_stop(&r, &then));
                    // The log knows more, but an agent without open files may not have written it.
                    let heard = |raw: &RawSignal| !runs.ingest(&id, raw, None).is_empty();
                    let ended = || {
                        heard(&RawSignal::Log(log))
                            || printed.is_some_and(|line| heard(&RawSignal::Printed(line)))
                    };
                    if still && ended() {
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
