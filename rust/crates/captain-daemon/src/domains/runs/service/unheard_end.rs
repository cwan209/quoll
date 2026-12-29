//! An agent whose turn ended without a word to the daemon. Claude Code could not start its Stop hooks
//! on a computer with too many open files, so the run counted as working; the tests it waited for in
//! the background were gone, and after 15 minutes the person got a card (Luke, 12/29). The agent hears
//! of it before the person does.

use std::collections::HashMap;

use captain_adapters::{AgentEvent, Origin, RawSignal};
use captain_core::{Confidence, Run, RunRecord, RunRole, RunState, TaskIntent};

use super::{Runs, lock};

/// Until the end of a turn is heard again: each costs a turn, and hooks may fail for hours.
const MOST: u32 = 2;

const NOTE: &str = "[system] Quoll heard nothing from you for a while, not even that your turn ended. If you waited for a command in the background, look now whether it still runs and what it wrote: it may have ended or been stopped without a word to you. If it is gone without a result, run it again. Then go on with your task. If it still runs, or you wait for something else on purpose, end your turn.";

/// How often an agent was told since the daemon last heard a turn of its end, and when. By run id.
pub(super) type Nudges = HashMap<String, (u32, i64)>;

impl Runs {
    /// Keeps whether the hooks of a run reach the daemon, before anybody hears of `events`.
    pub(super) fn note_hooks(&self, run_id: &str, raw: &RawSignal, events: &[AgentEvent]) {
        let tells = |e: &AgentEvent| {
            matches!(
                e,
                AgentEvent::TurnEnded { .. } | AgentEvent::UserInput { .. }
            )
        };
        if !events.iter().any(tells) {
            return;
        }
        let deaf = &mut lock(&self.st).deaf;
        match raw {
            RawSignal::Log(_) | RawSignal::Printed(_) => {
                deaf.insert(run_id.to_owned());
            }
            RawSignal::Hook { .. } => {
                deaf.remove(run_id);
            }
            _ => {}
        }
    }

    /// Whether the last turn of the run ended without its hooks, and none was heard since.
    #[must_use]
    pub fn is_deaf(&self, run_id: &str) -> bool {
        lock(&self.st).deaf.contains(run_id)
    }

    /// The agent says that it works. When its hooks do not run, nothing else says that a turn
    /// began, and then nobody would look for the end of it either (real Claude, 12/29).
    pub(super) fn begins_unheard(&self, run: &Run) {
        if run.state == RunState::Idle && self.is_deaf(&run.id) {
            self.transition(
                &run.id,
                RunState::Working,
                Confidence::Certain,
                "status:working",
                None,
            );
        }
    }

    /// The daemon heard a turn of the run end.
    pub(super) fn heard_end(&self, run_id: &str) {
        lock(&self.nudges).remove(run_id);
    }

    /// Whether a run that shows nothing is still the agent's to look into, not the person's.
    pub(super) fn nudge(&self, r: &RunRecord, now: i64) -> bool {
        let run = &r.run;
        if !matches!(run.role, RunRole::Worker | RunRole::Leader) || run.trial_id.is_some() {
            return false;
        }
        // Not under the lock (`store.rs` says why).
        let has_work = self.has_work(run);
        {
            let mut all = lock(&self.nudges);
            let (n, at) = all.get(&run.id).copied().unwrap_or_default();
            // It has as long to answer as it had to say something.
            if n > 0 && now - at < self.opts.reaper.silent_ms {
                return true;
            }
            if n >= MOST || !has_work {
                return false;
            }
            all.insert(run.id.clone(), (n + 1, now));
        }
        let Some(me) = self.me() else { return false };
        let id = run.id.clone();
        tokio::spawn(async move {
            if let Err(e) = me.send_or_resume(&id, NOTE, Origin::System).await {
                tracing::warn!(run_id = id, error = %e, "a silent agent could not be told");
            }
        });
        true
    }

    /// Its task is not handed over, and it waits for no answer.
    fn has_work(&self, run: &Run) -> bool {
        let Some(task) = &run.task_id else {
            return false;
        };
        let read = self.store.query(|c| {
            let open = c.task_row(task)?.intent == TaskIntent::Todo;
            Ok::<_, captain_protocol::CaptainError>(open && c.ask_open_of_run(&run.id)?.is_empty())
        });
        read.unwrap_or(false)
    }
}
