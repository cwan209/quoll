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
    pub fn note_wait(&self, run_id: &str, name: Option<String>, has_it: Option<String>) {
        let now = self.rt.clock.now_ms();
        let news = {
            let mut all = lock(&self.waits);
            if let Some(name) = name {
                let on = WaitsFor {
                    name,
                    run_id: has_it,
                };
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
            } else {
                all.remove(run_id).is_some()
            }
        };
        if news {
            self.tell_activity(run_id);
        }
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
            },
            since: 1000,
            heard: 9000,
        };
        assert!(only_waits(&wait, None));
        assert!(only_waits(&wait, Some(900)), "it wrote code before");
        assert!(!only_waits(&wait, Some(1001)));
    }
}
