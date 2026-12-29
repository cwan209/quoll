//! A worker whose hooks do not run, because the computer has no open file left, can run no command
//! either. Reminded at once to hand over (`worker_handover.rs`) it only said again that it could not
//! work, and the person got the card about a worker that ended its turn twice (real Claude Code,
//! 12/29). So it is reminded after a pause, and a reminder that no hook told of does not count.

use std::collections::HashMap;
use std::time::Duration;

use captain_core::{Run, RunState};

use super::handover_told::Told;
use super::worker_handover::WorkerHandover;

/// Before the first reminder. Each next pause is twice as long: half an hour in all, as for work
/// that cannot be delivered.
const PAUSE_S: f64 = 60.0;
const MOST: u32 = 5;

#[derive(Debug, Default)]
struct Worker {
    pauses: u32,
    /// It was reminded, and no hook has told of the turn that began with it.
    missed: bool,
}

#[derive(Debug, Default)]
pub(super) struct Unheard(HashMap<String, Worker>);

impl Unheard {
    /// A turn ended. How many pauses there were before the one to make now; `None` for a turn that
    /// was heard, or when there were enough.
    fn turn_ended(&mut self, run_id: &str, deaf: bool) -> Option<u32> {
        let w = self.0.entry(run_id.to_owned()).or_default();
        if !deaf && !w.missed {
            self.0.remove(run_id);
            return None;
        }
        w.missed = false;
        w.pauses += 1;
        (w.pauses <= MOST).then(|| w.pauses - 1)
    }

    pub(super) fn reminded(&mut self, run_id: &str) {
        if let Some(w) = self.0.get_mut(run_id) {
            w.missed = true;
        }
    }

    pub(super) fn prompt_heard(&mut self, run_id: &str) {
        if let Some(w) = self.0.get_mut(run_id) {
            w.missed = false;
        }
    }

    fn pauses(&self, run_id: &str) -> u32 {
        self.0.get(run_id).map_or(0, |w| w.pauses)
    }
}

impl WorkerHandover {
    /// Waits while the hooks of `run` do not reach the daemon. `false` when it did something else
    /// meanwhile, which has an end of its own.
    pub(super) async fn hears_again(&self, run: &Run) -> bool {
        let deaf = self.rt.run_control().is_deaf(&run.id);
        let Some(before) = self.lock().unheard.turn_ended(&run.id, deaf) else {
            return true;
        };
        if self.told(&run.id) == Told::Reminded {
            self.set_told(&run.id, Told::Nothing);
        }
        let first = self.rt.config.seconds("CAPTAIN_UNHEARD_SECONDS", PAUSE_S);
        let pause = Duration::from_secs_f64(first) * 2_u32.pow(before);
        tokio::select! {
            () = self.rt.shutdown.cancelled() => return false,
            () = tokio::time::sleep(pause) => {}
        }
        let rests = |r: &Run| r.state == RunState::Idle;
        self.lock().unheard.pauses(&run.id) == before + 1
            && self
                .store
                .query(|c| c.run_get(&run.id))
                .is_ok_and(|r| rests(&r.run))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_worker_that_is_not_heard_gets_a_pause_and_not_for_ever() {
        let mut u = Unheard::default();
        assert_eq!(u.turn_ended("r", false), None);
        assert_eq!(u.turn_ended("r", true), Some(0));
        u.reminded("r");
        // Its hooks ran again only as that turn ended.
        assert_eq!(u.turn_ended("r", false), Some(1));
        u.reminded("r");
        u.prompt_heard("r");
        assert_eq!(u.turn_ended("r", false), None);
        assert_eq!(u.pauses("r"), 0);

        for n in 0..MOST {
            assert_eq!(u.turn_ended("r", true), Some(n));
        }
        assert_eq!(u.turn_ended("r", true), None);
    }
}
