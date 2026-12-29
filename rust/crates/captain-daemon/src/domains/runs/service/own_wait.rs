//! An agent that ended its turn while a shell loop of its own sleeps until a port or a file is there.
//! Its task said "Working" all that time (Luke, 12/29). Such a command often goes on to the real
//! work, `until …; do sleep 5; done; make test`, so its processes say whether it still waits.

use std::sync::Arc;
use std::time::Duration;

use captain_adapters::OwnWait;
use captain_core::{RunState, WaitsFor};

use super::{Runs, lock};
use crate::supervisor::cpu_time;

const FIRST_LOOK: Duration = Duration::from_secs(1);
/// Well within the time after which a wait nobody speaks of ends (`turns.rs`).
const EVERY: Duration = Duration::from_secs(10);
/// Looks without a sleep: between two of them the loop looks at what it waits for.
const AWAKE: u32 = 2;

/// Whether `text` names the task: containers of a task carry its id in their name.
fn names(text: &str, task_id: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (text, id) = (text.to_lowercase(), task_id.to_lowercase());
    text.match_indices(&id).any(|(at, _)| {
        let after = text.get(at + id.len()..).and_then(|t| t.chars().next());
        !after.is_some_and(word)
    })
}

impl Runs {
    /// The turn that ended at `turn` left `wait` behind.
    pub(super) fn follow_own_wait(&self, run_id: &str, turn: &str, wait: OwnWait) {
        let Some(me) = self.me() else { return };
        let (id, turn) = (run_id.to_owned(), turn.to_owned());
        tokio::spawn(async move { me.watch_own_wait(&id, &turn, wait).await });
    }

    async fn watch_own_wait(self: Arc<Self>, run_id: &str, turn: &str, wait: OwnWait) {
        let on = WaitsFor {
            run_id: self.holder(run_id, &wait),
            name: wait.what.unwrap_or(wait.command),
            command: Some(true),
        };
        let mut awake = 0;
        let mut next = FIRST_LOOK;
        loop {
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(next) => {}
            }
            next = EVERY;
            // Another turn has its own.
            if self.last_turn_end(run_id).as_deref() != Some(turn) {
                return;
            }
            if !matches!(self.record(run_id), Ok(r) if r.run.state == RunState::Idle) {
                break;
            }
            awake = if self.sleeps(run_id).await {
                0
            } else {
                awake + 1
            };
            if awake == 0 {
                self.set_own_wait(run_id, &on);
            } else if awake >= AWAKE {
                self.end_wait(run_id, true);
            }
        }
        self.end_wait(run_id, true);
    }

    async fn sleeps(&self, run_id: &str) -> bool {
        let Some(claude) = lock(&self.st).claude_pids.get(run_id).copied() else {
            return false;
        };
        let look = tokio::task::spawn_blocking(move || cpu_time::sleeps_below(claude));
        matches!(look.await, Ok(Ok(true)))
    }

    /// The agent of another task that the command names.
    fn holder(&self, run_id: &str, wait: &OwnWait) -> Option<String> {
        let text = format!("{} {}", wait.what.as_deref().unwrap_or(""), wait.command);
        let own = self.record(run_id).ok()?.run.task_id;
        let live = self.store.query(captain_core::Core::runs_active).ok()?;
        let other = live.into_iter().find(|r| {
            r.run.task_id != own && r.run.task_id.as_deref().is_some_and(|t| names(&text, t))
        });
        other.map(|r| r.run.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_names_the_task_that_has_it() {
        let text = "while docker ps | grep -q shop-T_ab12-emulator-1; do sleep 5; done";
        assert!(names(text, "t_ab12"));
        assert!(!names(text, "t_ab1"));
        assert!(!names(
            "while nc -z localhost 7010; do sleep 5; done",
            "t_ab12"
        ));
    }
}
