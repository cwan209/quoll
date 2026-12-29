//! Which agents only wait for their turn (`capi turn`, protocol 1.98): the app said "Working" of an
//! agent that sat waiting for the Docker tests of another task (Luke, 12/28).

use std::collections::HashMap;

use captain_core::{Run, RunState, WaitsFor};

use super::{Runs, lock};

/// `capi turn` says it every 20 s. One that was killed says nothing more.
const SILENT_MS: i64 = 60_000;

#[derive(Debug)]
pub(super) struct Wait {
    on: WaitsFor,
    since: i64,
    heard: i64,
}

/// By run id.
pub(super) type Waits = HashMap<String, Wait>;

/// Whether all that the agent does is wait: `worked`, when its tools last showed work. It may well
/// write code while its tests wait in the background.
fn only_waits(wait: &Wait, worked: Option<i64>) -> bool {
    worked.is_none_or(|at| at <= wait.since)
}

impl Runs {
    /// A heartbeat of the run, which says what it waits for or that it waits for nothing.
    pub fn note_turn(&self, run_id: &str, name: Option<String>, has_it: Option<String>) {
        let Some(name) = name else {
            return self.end_wait(run_id, false);
        };
        let on = WaitsFor {
            name,
            run_id: has_it,
            command: None,
        };
        self.set_wait(run_id, on);
    }

    /// A command of its own sleeps in the background (`own_wait.rs`). A turn it waits for says more.
    pub(super) fn set_own_wait(&self, run_id: &str, on: &WaitsFor) {
        if !self.waits_for_turn(run_id) {
            self.set_wait(run_id, on.clone());
        }
    }

    fn set_wait(&self, run_id: &str, on: WaitsFor) {
        let now = self.rt.clock.now_ms();
        let news = {
            let mut all = lock(&self.waits);
            let was = all.get(run_id);
            let news = was.is_none_or(|w| w.on != on);
            let since = was.map_or(now, |w| w.since);
            let wait = Wait {
                on,
                since,
                heard: now,
            };
            all.insert(run_id.to_owned(), wait);
            news
        };
        if news {
            self.tell_activity(run_id);
        }
    }

    /// It waits no more for a turn, or for a `command` of its own.
    pub(super) fn end_wait(&self, run_id: &str, command: bool) {
        let gone = {
            let mut all = lock(&self.waits);
            let its = |w: &Wait| (w.on.command == Some(true)) == command;
            all.get(run_id).is_some_and(its) && all.remove(run_id).is_some()
        };
        if gone {
            self.tell_activity(run_id);
        }
    }

    pub(super) fn waits_for_turn(&self, run_id: &str) -> bool {
        lock(&self.waits)
            .get(run_id)
            .is_some_and(|w| w.on.command.is_none())
    }

    /// Whoever waited and is not heard of any more does not wait.
    pub fn end_silent_waits(&self) {
        let now = self.rt.clock.now_ms();
        let silent: Vec<String> = lock(&self.waits)
            .extract_if(|_, w| now - w.heard > SILENT_MS)
            .map(|(id, _)| id)
            .collect();
        for id in silent {
            self.tell_activity(&id);
        }
    }

    pub(super) fn is_waiting(&self, run_id: &str) -> bool {
        lock(&self.waits).contains_key(run_id)
    }

    /// `run` with what it waits for, for clients. Its turn may be over: Claude is told when a
    /// background command ends.
    pub(super) fn with_wait(&self, mut run: Run) -> Run {
        if matches!(run.state, RunState::Working | RunState::Idle) {
            let worked = lock(&self.activities).get(&run.id).map(|(_, at)| *at);
            run.waits_for = lock(&self.waits)
                .get(&run.id)
                .filter(|w| only_waits(w, worked))
                // Once its next turn began it does more than wait for its command.
                .filter(|w| w.on.command.is_none() || run.state == RunState::Idle)
                .map(|w| w.on.clone());
        }
        run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_works_while_the_tests_wait_does_not_only_wait() {
        let wait = Wait {
            on: WaitsFor {
                name: "bbtest".into(),
                run_id: None,
                command: None,
            },
            since: 1000,
            heard: 9000,
        };
        assert!(only_waits(&wait, None));
        assert!(only_waits(&wait, Some(900)), "it wrote code before");
        assert!(!only_waits(&wait, Some(1001)));
    }
}
