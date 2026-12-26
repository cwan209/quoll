//! An agent whose turn ended while its own command runs on: a test suite it started in the background
//! wakes it when it is through. Until then it is at work, but a command may also hang for good.

use serde_json::Value;

use super::Runs;
use crate::clock::ms_from_iso;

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
