//! An agent whose turn ended while its own command runs on: a test suite it started in the background
//! wakes it when it is through. Until then it is at work, but a command may also hang for good.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use super::{Runs, lock};
use crate::clock::ms_from_iso;
use crate::supervisor::cpu_time;

/// How long after its turn nobody needs to look.
const LONGEST_MS: i64 = 60 * 60 * 1000;

fn waits(turn: &Value, now_ms: i64) -> bool {
    let at = turn.get("at").and_then(Value::as_str).and_then(ms_from_iso);
    turn.get("backgroundWork") == Some(&Value::Bool(true))
        && at.is_some_and(|t| now_ms - t < LONGEST_MS)
}

impl Runs {
    pub fn waits_in_background(&self, run_id: &str) -> bool {
        let turn = self.last_turn(run_id);
        turn.is_some_and(|t| waits(&t, self.rt.clock.now_ms()))
    }

    /// The processor time of each process under the run's Claude, by pid. `None` until a hook named
    /// that Claude, as after a restart of the daemon, and while it waits for its turn (`capi turn`),
    /// which is no command that hangs.
    pub async fn own_commands(&self, run_id: &str) -> Option<HashMap<i32, Duration>> {
        if self.waits_for_turn(run_id) {
            return None;
        }
        let claude = lock(&self.st).claude_pids.get(run_id).copied()?;
        let read = tokio::task::spawn_blocking(move || cpu_time::below(claude));
        read.await.ok()?.ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::clock::iso_from_ms;

    #[test]
    fn a_command_that_hangs_is_not_waited_for_forever() {
        let turn = |background: bool| json!({"backgroundWork": background, "at": iso_from_ms(0)});
        assert!(waits(&turn(true), 20 * 60 * 1000));
        assert!(!waits(&turn(true), LONGEST_MS));
        assert!(!waits(&turn(false), 1000));
        assert!(!waits(&json!({"backgroundWork": true}), 1000));
    }
}
