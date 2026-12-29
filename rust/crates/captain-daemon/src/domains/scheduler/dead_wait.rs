//! An agent that ended its turn to wait for a command of its own, and the command hangs: nothing
//! wakes it, and for an hour nobody looks (`runs/service/own_command.rs`). A script without a time
//! limit waited for a site that had not come up, and its task stood still for the whole hour (real
//! Claude, 12/28).
//!
//! What does hardly any work for ten minutes is told to the agent, never to the person: it knows
//! what it waits for. A command may wait on purpose, for something far away, so it hears of the
//! same processes once, and only where its task would otherwise count as standing still.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use captain_adapters::Origin;
use captain_protocol::CaptainError;

use super::stalled::{Why, still};
use super::watchdog::Watchdog;

/// Passes of the watchdog, 30 s each.
const PASSES: u32 = 20;
/// Processor time in all those passes that is no work: about 1% of one core.
const IDLE: Duration = Duration::from_secs(6);

const NOTE: &str = "You ended your turn to wait for a command in the background, but its processes have done almost nothing for about ten minutes. It may wait for something that never comes, such as a server that did not start. Look at its output and at what it waits for. If it hangs, stop that process by its pid, mend the cause, and run it again with a time limit; if you no longer need it, finish the task without it. If it waits on purpose, leave it running and end your turn.";

/// Passes in which nothing of the agent's runs any more: Claude tells it within seconds.
const GONE: u32 = 4;

const GONE_NOTE: &str = "You ended your turn to wait for a command in the background, but none of yours runs any more and nobody told you so: it ended, or it was stopped. Look at its output. If it is there, go on with your task; if the command was cut off without a result, run it again.";

/// Processor time by pid.
type Used = HashMap<i32, Duration>;

/// What is known of one agent's commands.
#[derive(Debug, Default)]
pub(super) struct Wait {
    last: Used,
    worked: Duration,
    passes: u32,
    /// Those there at every look: a loop starts another `sleep` each time.
    stayed: HashSet<i32>,
    told: HashSet<i32>,
    /// Passes without any process.
    none: u32,
}

impl Wait {
    /// Nothing runs; whether the agent is to hear of it, which it does once.
    fn nothing(&mut self) -> bool {
        self.passes = 0;
        self.none = self.none.saturating_add(1);
        self.none == GONE
    }

    /// Counts one look; whether the agent is to hear of it.
    fn look(&mut self, now: Used) -> bool {
        // A process that is new since brings all it used.
        let worked: Duration = now
            .iter()
            .map(|(pid, t)| t.saturating_sub(self.last.get(pid).copied().unwrap_or_default()))
            .sum();
        let first = self.passes == 0;
        self.last = now;
        self.none = 0;
        self.worked += worked;
        self.stayed.retain(|pid| self.last.contains_key(pid));
        if first || self.worked >= IDLE {
            self.worked = Duration::ZERO;
            self.passes = 1;
            self.stayed = self.last.keys().copied().collect();
            return false;
        }
        self.passes += 1;
        if self.passes <= PASSES {
            return false;
        }
        // The next look begins another ten minutes, with what is there then.
        self.passes = 0;
        if self.stayed.is_subset(&self.told) {
            return false;
        }
        self.told = self.last.keys().copied().collect();
        true
    }
}

impl Watchdog {
    /// The agents whose tasks stand still but for a command of theirs in the background.
    fn only_wait(&self) -> Result<Vec<String>, CaptainError> {
        let rc = self.rt.run_control();
        let found = self.outside(true, |c, out| {
            still(
                c,
                &super::next_step::Outside {
                    background: &|_| false,
                    startable: HashSet::new(),
                    ..*out
                },
            )
        })?;
        Ok(found
            .into_iter()
            .filter_map(|s| match s.why {
                Why::Quiet(run) if rc.waits_in_background(&run) => Some(run),
                _ => None,
            })
            .collect())
    }

    /// Tells every agent whose command hangs.
    pub(super) async fn wake_from_dead_waits(&self) -> Result<(), CaptainError> {
        let runs = self.only_wait()?;
        // What an agent was told stays known while it looks into it.
        let live = self.store.query(captain_core::Core::runs_active)?;
        self.lock().waits.retain(|id, wait| {
            if !runs.contains(id) {
                wait.passes = 0;
                wait.none = 0;
                wait.worked = Duration::ZERO;
            }
            live.iter().any(|r| r.run.id == *id)
        });
        let rc = self.rt.run_control();
        for run in runs {
            let Some(used) = rc.own_commands(&run).await else {
                continue;
            };
            let (hangs, note) = {
                let mut st = self.lock();
                let wait = st.waits.entry(run.clone()).or_default();
                if used.is_empty() {
                    (wait.nothing(), GONE_NOTE)
                } else {
                    (wait.look(used), NOTE)
                }
            };
            // It may have been woken meanwhile.
            if hangs && rc.waits_in_background(&run) {
                tracing::warn!(run, "an agent waits for a command that does nothing");
                rc.write_to_agent(&run, note, "", Origin::System).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(of: &[(i32, u64)]) -> Used {
        of.iter()
            .map(|(pid, s)| (*pid, Duration::from_secs(*s)))
            .collect()
    }

    /// How many looks until the agent hears of it, if it does within an hour.
    fn told_after(wait: &mut Wait, at: impl Fn(u64) -> Used) -> Option<u64> {
        (1..=120).find(|n| wait.look(at(*n)))
    }

    #[test]
    fn a_command_that_does_nothing_is_told_once() {
        let mut wait = Wait::default();
        let hangs = |_| used(&[(7, 40), (8, 0)]);
        assert_eq!(told_after(&mut wait, hangs), Some(u64::from(PASSES) + 1));
        assert_eq!(told_after(&mut wait, hangs), None);
        // Another one hangs beside it.
        assert!(told_after(&mut wait, |_| used(&[(7, 40), (9, 0)])).is_some());
    }

    #[test]
    fn a_loop_that_sleeps_is_told_once() {
        let mut wait = Wait::default();
        let pid = |n: u64| 100 + i32::try_from(n).unwrap();
        assert!(told_after(&mut wait, |n| used(&[(7, 0), (pid(n), 0)])).is_some());
        let later = |n| used(&[(7, 0), (pid(n + 200), 0)]);
        assert_eq!(told_after(&mut wait, later), None);
    }

    #[test]
    fn a_command_that_is_gone_is_told_once() {
        let mut wait = Wait::default();
        wait.look(used(&[(7, 1)]));
        let told: Vec<u32> = (1..=100).filter(|_| wait.nothing()).collect();
        assert_eq!(told, [GONE]);
    }

    #[test]
    fn a_command_that_works_is_left_alone() {
        assert_eq!(told_after(&mut Wait::default(), |n| used(&[(7, n)])), None);
        // Test runners start a new process for every file.
        let files = |n: u64| used(&[(7, 1), (100 + i32::try_from(n).unwrap(), 2)]);
        assert_eq!(told_after(&mut Wait::default(), files), None);
    }

    #[test]
    fn the_ten_minutes_begin_when_it_stops_working() {
        let mut wait = Wait::default();
        let told = told_after(&mut wait, |n| used(&[(7, 10 * n.min(30))]));
        assert_eq!(told, Some(30 + u64::from(PASSES)));
    }
}
