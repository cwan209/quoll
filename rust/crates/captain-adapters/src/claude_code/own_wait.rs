//! A background command that only sleeps until something happens: `until nc -z localhost 7010; do
//! sleep 5; done; make test`. Claude ended its turn and is told when the command ends.

use serde_json::Value;

use crate::types::OwnWait;

fn sleeps(command: &str) -> bool {
    let word = |c: char| c.is_whitespace() || "();&|{}`".contains(c);
    command.split(word).any(|w| w == "sleep")
}

/// The first of the Stop hook's `background_tasks` that sleeps. Claude cuts both texts at 1000
/// characters.
pub(super) fn own_wait(tasks: &Value) -> Option<OwnWait> {
    let text = |t: &Value, key: &str| t.get(key).and_then(Value::as_str).map(str::to_owned);
    tasks.as_array()?.iter().find_map(|t| {
        let command = text(t, "command").filter(|c| sleeps(c))?;
        Some(OwnWait {
            what: text(t, "description").filter(|d| !d.trim().is_empty()),
            command,
        })
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_command_that_sleeps_is_a_wait() {
        let of = |command: &str| {
            let run = json!({ "id": "b0", "type": "subagent", "description": "Look around" });
            let shell = json!({ "id": "b1", "type": "shell", "command": command, "description": "Wait for the port" });
            own_wait(&json!([run, shell])).and_then(|w| w.what)
        };
        let waits = Some("Wait for the port".to_owned());
        assert_eq!(
            of("while nc -z localhost 7010; do sleep 5; done; make test"),
            waits
        );
        assert_eq!(of("until [ -f done ]; do\n\tsleep 1\ndone"), waits);
        assert_eq!(of("make test"), None);
        assert_eq!(of("pytest tests/sleep_test.py"), None);
        assert_eq!(own_wait(&json!("no")), None);
    }
}
