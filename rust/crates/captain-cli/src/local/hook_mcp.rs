//! `capi hook PreToolUse` for the calls that reach the web or an MCP server. What only reads
//! (`captain_protocol::reads`) is allowed here, in every role, before Claude's rules or auto mode's
//! classifier see it (Luke 12/22: "All the read access should be allowed").
//!
//! With `--asks` the daemon hears of the rest first and may ask the person (`outside_write.rs` there);
//! the hook then waits for their decision.
//!
//! Else it depends on the role. `--mcp-reads` (workers) leaves it to Claude: the classifier, or a
//! card. `--user-mcp` is for roles that never ask (Captain, leaders, verifiers): a sent mail or a
//! changed file cannot be taken back and nobody watches them, so it is refused with a way out.

use captain_protocol::reads;
use serde_json::{Value, json};

const REFUSED: &str = "Quoll: this role never asks the person, so it only runs the person's \
MCP tools that read. For a change (send, create, edit, delete…), start a worker task for it or ask \
the person to do it.";

const UNDECIDED: &str = "Not run: Quoll does not answer, so the person could not decide about this \
call. That is no refusal: make exactly the same call again when you go on.";

/// Who decides when a call does more than read.
#[derive(Debug, Clone, Copy)]
pub enum Rest<'a> {
    /// Claude's own rules.
    Claude,
    /// Nobody: refused, except for the run's own servers (the connectors' proxy, which gates them).
    Refused { own: &'a [&'a str] },
}

/// The decision for `payload`, or `None` to leave the call to Claude's own rules.
#[must_use]
pub fn output(payload: &Value, rest: Rest<'_>) -> Option<String> {
    let name = payload.get("tool_name").and_then(Value::as_str)?;
    let (decision, reason) = if reads::only_reads(name, payload.get("tool_input")) {
        ("allow", "Quoll: this call only reads.")
    } else {
        let Rest::Refused { own } = rest else {
            return None;
        };
        let (server, _) = name.strip_prefix("mcp__")?.split_once("__")?;
        if own.contains(&server) {
            return None;
        }
        ("deny", REFUSED)
    };
    Some(says(decision, reason))
}

/// The refusal of a call that does more than read, for an agent whose hook can only refuse (Codex).
#[must_use]
pub fn refused(payload: &Value) -> Option<String> {
    let name = payload.get("tool_name").and_then(Value::as_str)?;
    name.strip_prefix("mcp__")?;
    (!reads::only_reads(name, payload.get("tool_input"))).then(|| says("deny", REFUSED))
}

/// The yes to a request for approval of a call that only reads: Codex asks about every tool of an
/// MCP server that does not call itself read-only, and each was a card.
#[must_use]
pub fn needs_no_card(payload: &Value) -> Option<String> {
    let name = payload.get("tool_name").and_then(Value::as_str)?;
    name.strip_prefix("mcp__")?;
    reads::only_reads(name, payload.get("tool_input")).then(|| {
        json!({"hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": { "behavior": "allow" },
        }})
        .to_string()
    })
}

/// The answer for a call the daemon would ask about, when it is not there.
#[must_use]
pub fn undecided() -> String {
    says("deny", UNDECIDED)
}

fn says(decision: &str, reason: &str) -> String {
    json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": decision,
        "permissionDecisionReason": reason,
    }})
    .to_string()
}

/// Whether the daemon has a say in `payload`: an MCP call that does more than read. For one through a
/// server of the run's own, `Some(true)`.
#[must_use]
pub fn may_ask(args: &[String], payload: &Value) -> Option<bool> {
    let own = match args.get(1).map(String::as_str) {
        Some("--user-mcp") => args.get(2).map_or("", String::as_str),
        Some("--mcp-reads") => "",
        _ => return None,
    };
    let name = payload.get("tool_name").and_then(Value::as_str)?;
    let (server, _) = name.strip_prefix("mcp__")?.split_once("__")?;
    (args.last().is_some_and(|a| a == "--asks")
        && !reads::only_reads(name, payload.get("tool_input")))
    .then(|| own.split(',').any(|o| o == server))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn decide(name: &str, input: &Value, rest: Rest<'_>) -> Option<String> {
        let out = output(&json!({ "tool_name": name, "tool_input": input }), rest)?;
        let v: Value = serde_json::from_str(&out).unwrap();
        Some(
            v["hookSpecificOutput"]["permissionDecision"]
                .as_str()?
                .to_owned(),
        )
    }

    const REFUSE: Rest<'_> = Rest::Refused { own: &["jira"] };

    #[test]
    fn codex_is_refused_changes_and_asks_nobody_about_reads() {
        let no = |name: &str| refused(&json!({ "tool_name": name, "tool_input": {} })).is_some();
        assert!(no("mcp__tickets__create_issue"));
        assert!(!no("mcp__tickets__get_issue"));
        assert!(!no("Bash"));
        let yes = |name: &str| needs_no_card(&json!({ "tool_name": name })).is_some();
        assert!(yes("mcp__tickets__get_issue"));
        assert!(!yes("mcp__tickets__create_issue"));
        assert!(!yes("Bash"));
    }

    #[test]
    fn reads_run_in_every_role() {
        for rest in [REFUSE, Rest::Claude] {
            for (name, input) in [
                ("mcp__claude_ai_Notion__notion-get-self", json!({})),
                (
                    "mcp__claude_ai_Gmail__search_threads",
                    json!({"query": "x"}),
                ),
                ("mcp__jira__getJiraIssue", json!({"key": "A-1"})),
                ("mcp__db__run_query", json!({"sql": "select 1"})),
                ("WebFetch", json!({"url": "https://example.com"})),
                ("WebSearch", json!({"query": "x"})),
            ] {
                assert_eq!(
                    decide(name, &input, rest).as_deref(),
                    Some("allow"),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn the_daemon_hears_of_changes_only() {
        let asks = |args: &[&str], name: &str| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            may_ask(&args, &json!({ "tool_name": name, "tool_input": {} }))
        };
        let worker = ["PreToolUse", "--mcp-reads", "--asks"];
        let gated = ["PreToolUse", "--user-mcp", "jira", "--asks"];
        let create = "mcp__wiki__createPage";
        assert_eq!(asks(&worker, create), Some(false));
        assert_eq!(asks(&gated, create), Some(false));
        assert_eq!(asks(&gated, "mcp__jira__createJiraIssue"), Some(true));
        assert_eq!(
            asks(&worker[..2], create).or(asks(&gated[..3], create)),
            None
        );
        assert_eq!(asks(&worker, "mcp__wiki__getPage"), None);
        assert_eq!(asks(&worker, "WebFetch"), None);
    }

    #[test]
    fn the_rest_is_refused_or_left_to_claude() {
        for (name, input) in [
            ("mcp__claude_ai_Gmail__send_message", json!({})),
            ("mcp__claude_ai_Google_Drive__trash_file", json!({})),
            ("mcp__srv__get_or_create", json!({})),
            ("mcp__db__run_query", json!({"sql": "delete from t"})),
            ("mcp__srv__get_secret", json!({})),
            ("mcp__srv__frobnicate", json!({})),
        ] {
            assert_eq!(
                decide(name, &input, REFUSE).as_deref(),
                Some("deny"),
                "{name}"
            );
            assert_eq!(decide(name, &input, Rest::Claude), None, "{name}");
        }
        // Not MCP, or the run's own server: Claude's rules and the proxy decide.
        for name in ["Bash", "WebFetch", "mcp__jira__createIssue"] {
            assert_eq!(decide(name, &json!({}), REFUSE), None, "{name}");
        }
    }
}
