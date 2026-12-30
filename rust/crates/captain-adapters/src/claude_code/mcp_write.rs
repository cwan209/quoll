//! Calls of MCP tools that change something, in Claude's hooks (code.claude.com/docs/en/hooks).
//!
//! Measured with Claude Code 2.1.358 (12/30): what auto mode refuses fires `PermissionDenied` and no
//! `PermissionRequest`; a yes of `PreToolUse` runs the call without auto mode's check. A tool its
//! server marks `anthropic/requiresUserInteraction` is refused in spite of either hook's yes.

use captain_protocol::reads;
use serde_json::{Value, json};

use super::approval_reply;
use crate::outside_writes::{HardRules, OutsideWrite, WriteStage};
use crate::types::ApprovalDecision;

/// `autoMode.hard_deny`. What the hook hears of a refusal does not say which kind of rule it was.
pub(super) const HARD_RULES: HardRules = HardRules {
    program: "claude",
    now: &["auto-mode", "config"],
    built_in: &["auto-mode", "defaults"],
    added: adds_hard_rules,
};

fn adds_hard_rules(now: &str, built_in: &str) -> Option<Vec<String>> {
    let rules = |said: &str| {
        let said: Value = serde_json::from_str(said).ok()?;
        said.get("hard_deny")?.as_array().cloned()
    };
    let (now, built_in) = (rules(now)?, rules(built_in)?);
    let added = now.iter().filter(|r| !built_in.contains(r));
    Some(
        added
            .map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_owned))
            .collect(),
    )
}

pub(super) fn seen(signal: &str, payload: &Value) -> Option<OutsideWrite> {
    let stage = match signal {
        "PreToolUse" => WriteStage::Wants,
        "PermissionDenied" => WriteStage::Refused,
        "PermissionRequest" => WriteStage::NeedsYes,
        _ => return None,
    };
    let tool = payload.get("tool_name")?.as_str()?;
    let input = payload.get("tool_input");
    let (server, name) = tool.strip_prefix("mcp__")?.split_once("__")?;
    if reads::only_reads(tool, input) {
        return None;
    }
    Some(OutsideWrite {
        stage,
        tool: tool.to_owned(),
        server: server.to_owned(),
        name: name.to_owned(),
        call: format!("{tool}\0{}", input.unwrap_or(&Value::Null)),
    })
}

pub(super) fn reply(stage: WriteStage, decision: &ApprovalDecision) -> String {
    match stage {
        WriteStage::NeedsYes => approval_reply(decision),
        WriteStage::Refused => json!({ "hookSpecificOutput": {
            "hookEventName": "PermissionDenied",
            "retry": decision.allow,
        }})
        .to_string(),
        WriteStage::Wants => {
            let (word, why) = if decision.allow {
                ("allow", "The person allowed this call in Quoll.")
            } else {
                ("deny", "The person did not allow this call.")
            };
            json!({ "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": word,
                "permissionDecisionReason": decision.message.as_deref().unwrap_or(why),
            }})
            .to_string()
        }
    }
}

/// `mcp__claude_ai_Atlassian__createJiraIssue` → `Atlassian: create jira issue`.
pub(super) fn title(tool: &str) -> Option<String> {
    let (server, name) = tool.strip_prefix("mcp__")?.split_once("__")?;
    let server = server.strip_prefix("claude_ai_").unwrap_or(server);
    let mut words = String::new();
    let mut lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && lower {
            words.push(' ');
        }
        lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        words.push(if matches!(c, '_' | '-') {
            ' '
        } else {
            c.to_ascii_lowercase()
        });
    }
    Some(format!("{}: {}", server.replace('_', " "), words.trim()))
}

/// What the call is given, a line for each field: as JSON a ticket's text was one long line full of
/// `\n`. All of it, however long, since the person answers for it. What it is called comes first: a
/// folded card shows only the first line or two. The tool's own name comes last.
pub(super) fn content(tool: &str, input: Option<&Value>) -> String {
    let mut out: Vec<String> = Vec::new();
    match input {
        Some(Value::Object(fields)) => {
            let names = |key: &str| {
                matches!(
                    key.to_ascii_lowercase().as_str(),
                    "summary" | "title" | "subject" | "name"
                )
            };
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(key, _)| !names(key));
            for (key, value) in fields {
                out.push(match value {
                    Value::String(s) if s.contains('\n') => format!("{key}:\n{s}\n"),
                    Value::String(s) => format!("{key}: {s}"),
                    other => format!("{key}: {other}"),
                });
            }
        }
        Some(other) if !other.is_null() => out.push(other.to_string()),
        _ => {}
    }
    out.push(format!("({tool})"));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_calls_that_change_something_are_seen() {
        let seen = |signal: &str, tool: &str| {
            let p = json!({ "tool_name": tool, "tool_input": {"summary": "x"} });
            super::seen(signal, &p).map(|w| w.stage)
        };
        let create = "mcp__jira__createJiraIssue";
        assert_eq!(seen("PreToolUse", create), Some(WriteStage::Wants));
        assert_eq!(seen("PermissionDenied", create), Some(WriteStage::Refused));
        assert_eq!(
            seen("PermissionRequest", create),
            Some(WriteStage::NeedsYes)
        );
        assert_eq!(seen("PostToolUse", create), None);
        assert_eq!(seen("PreToolUse", "mcp__jira__getJiraIssue"), None);
        assert_eq!(seen("PreToolUse", "Bash"), None);
    }

    #[test]
    fn rules_that_no_yes_lifts_are_told_from_claudes_own() {
        let own = r#"{"hard_deny": ["Data Exfiltration"], "soft_deny": ["a"]}"#;
        let soft = r#"{"hard_deny": ["Data Exfiltration"], "soft_deny": ["a", "Jira"]}"#;
        let hard = r#"{"hard_deny": ["Data Exfiltration", "Jira"], "soft_deny": ["a"]}"#;
        assert_eq!(adds_hard_rules(own, own), Some(vec![]));
        assert_eq!(adds_hard_rules(soft, own), Some(vec![]));
        assert_eq!(adds_hard_rules(hard, own), Some(vec!["Jira".to_owned()]));
        assert_eq!(
            adds_hard_rules("", own).or(adds_hard_rules("{}", own)),
            None
        );
    }

    #[test]
    fn a_card_names_the_service_and_shows_the_whole_text() {
        let tool = "mcp__claude_ai_Atlassian_Rovo__createJiraIssue";
        assert_eq!(title(tool).unwrap(), "Atlassian Rovo: create jira issue");
        assert_eq!(title("mcp__x__add_comment").unwrap(), "x: add comment");
        let long = format!("Problem\n{}end", "y ".repeat(4000));
        let input = json!({ "projectKey": "DEMO", "fields": {"labels": ["a"]}, "text": long, "summary": "Add retries" });
        let shown = content(tool, Some(&input));
        assert!(shown.starts_with("summary: Add retries\n"));
        assert!(shown.contains("projectKey: DEMO\n"));
        assert!(shown.contains(r#"fields: {"labels":["a"]}"#));
        assert!(shown.contains(&format!("text:\n{long}\n")));
        assert!(shown.ends_with(&format!("({tool})")));
    }
}
