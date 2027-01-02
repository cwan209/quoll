//! Taking back a message the person sent. Codex 0.180.0 has no queue and gives nothing back: typed
//! while it works, a message joins the turn at once, and Esc stops the turn with every message left
//! in the conversation. So a message is never unread again, only its turn stopped.

use serde_json::Value;

use super::session_log::records;
use crate::claude_code::recall::flat;
use crate::types::{InputState, RecallKeys};

pub(super) const KEYS: RecallKeys = RecallKeys {
    // Never pressed: no message waits in Codex.
    pull_queue: "",
    stop_turn: "\u{1b}",
    // Ctrl-C, which also empties the box, would stop a turn.
    clear_box: "\u{15}",
};

fn said(item: &Value) -> Option<String> {
    (item["type"] == "UserMessage").then(|| {
        let parts = item["content"].as_array().into_iter().flatten();
        let text: Vec<&str> = parts.filter_map(|p| p["text"].as_str()).collect();
        flat(&text.join("\n"))
    })
}

/// Where the newest message holding `text` is, from the session's log (or its tail).
pub(super) fn input_state(log: &str, text: &str) -> InputState {
    let want = flat(text);
    let mut state = InputState::Unknown;
    let mut answered_any = false;
    if want.is_empty() {
        return state;
    }
    for (rec, _) in records(log) {
        let p = &rec["payload"];
        match p["type"].as_str() {
            Some("item_completed") if said(&p["item"]).is_some_and(|t| t.contains(&want)) => {
                state = InputState::Working {
                    first: !answered_any,
                };
            }
            Some("task_complete" | "turn_aborted") => {
                answered_any = true;
                if state != InputState::Unknown {
                    state = InputState::Done;
                }
            }
            _ => {}
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_is_worked_on_until_its_turn_is_over() {
        let line = |p: Value| json!({ "timestamp": "t", "payload": p }).to_string() + "\n";
        let user = |t: &str| {
            let content = [json!({ "type": "text", "text": t })];
            let item = json!({ "type": "UserMessage", "content": content });
            line(json!({ "type": "item_completed", "item": item }))
        };
        let end = line(json!({ "type": "task_complete" }));
        let stopped = line(json!({ "type": "turn_aborted" }));
        let working = |first| InputState::Working { first };
        assert_eq!(input_state(&user("fix it"), "other"), InputState::Unknown);
        assert_eq!(input_state(&user("fix\n  it"), "fix it"), working(true));
        let later = user("one") + &end + &user("two");
        assert_eq!(input_state(&later, "two"), working(false));
        assert_eq!(input_state(&later, "one"), InputState::Done);
        assert_eq!(input_state(&(later + &stopped), "two"), InputState::Done);
    }
}
