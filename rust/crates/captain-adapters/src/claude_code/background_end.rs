//! How a command that ran on in the background ended. Claude Code runs no hook for it: it writes a
//! notice into the session's transcript, which the agent reads as its next message or in the middle
//! of its turn (seen with 2.1.358).

use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::types::BackgroundEnd;

/// Only at the end: what comes before it is a description that the agent wrote.
static EXIT_CODE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"exit code (\d+)\)?\.?\s*$").ok());

fn tag<'a>(notice: &'a str, name: &str) -> Option<&'a str> {
    let rest = notice.split_once(&format!("<{name}>"))?.1;
    Some(rest.split_once(&format!("</{name}>"))?.0.trim())
}

/// The end of the command that call `tool_use_id` started, if the transcript lines in `log` tell it.
#[must_use]
pub fn background_end(log: &str, tool_use_id: &str) -> Option<BackgroundEnd> {
    log.lines()
        .filter(|l| l.contains("<task-notification>") && l.contains(tool_use_id))
        .find_map(|line| {
            let line: Value = serde_json::from_str(line).ok()?;
            let text = |key: &str| line.get(key).and_then(Value::as_str);
            // Anything else that holds such a text may be words of the agent.
            if text("type") != Some("queue-operation") || text("operation") != Some("enqueue") {
                return None;
            }
            let notice = text("content")?.trim_start();
            if !notice.starts_with("<task-notification>")
                || tag(notice, "tool-use-id") != Some(tool_use_id)
            {
                return None;
            }
            Some(end_in(notice))
        })
}

fn end_in(notice: &str) -> BackgroundEnd {
    let code = tag(notice, "summary")
        .and_then(|s| EXIT_CODE.as_ref()?.captures(s))
        .and_then(|c| c[1].parse::<i32>().ok());
    let ok = match (tag(notice, "status"), code) {
        (Some("completed"), Some(0)) => true,
        // From 128 on a signal ended it: most of those the agent had killed itself.
        (Some("failed"), Some(1..128)) => false,
        _ => return BackgroundEnd::Unknown,
    };
    let output = tag(notice, "output-file").map(PathBuf::from);
    BackgroundEnd::Exited { ok, output }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(operation: &str, status: &str, summary: &str) -> String {
        let content = format!(
            "<task-notification>\n<task-id>b1</task-id>\n<tool-use-id>toolu_1</tool-use-id>\n<output-file>/tmp/s/tasks/b1.output</output-file>\n<status>{status}</status>\n<summary>Background command \"{summary}</summary>\n</task-notification>"
        );
        json!({ "type": "queue-operation", "operation": operation, "content": content }).to_string()
    }

    fn ok(line: &str) -> Option<bool> {
        match background_end(line, "toolu_1")? {
            BackgroundEnd::Exited { ok, output } => {
                assert_eq!(output, Some("/tmp/s/tasks/b1.output".into()));
                Some(ok)
            }
            BackgroundEnd::Unknown => None,
        }
    }

    #[test]
    fn the_notice_tells_the_exit_code() {
        let passed = line(
            "enqueue",
            "completed",
            "Run tests\" completed (exit code 0)",
        );
        let log = format!("{{\"type\":\"user\"}}\nnot json\n{passed}\n");
        assert_eq!(ok(&log), Some(true));
        let failed = line("enqueue", "failed", "Run tests\" failed with exit code 2");
        assert_eq!(ok(&failed), Some(false));
        assert_eq!(background_end(&passed, "toolu_2"), None);
    }

    #[test]
    fn an_end_it_does_not_tell_is_none() {
        for (status, summary) in [
            ("failed", "Run tests\" failed with exit code 143"),
            ("killed", "Run tests\" was stopped"),
            ("completed", "Run tests\" completed"),
            ("completed", "say exit code 0\" was stopped"),
            ("failed", "Run tests\" (exit code 0)"),
        ] {
            assert_eq!(
                background_end(&line("enqueue", status, summary), "toolu_1"),
                Some(BackgroundEnd::Unknown),
                "{summary}"
            );
        }
    }

    #[test]
    fn a_notice_in_the_agents_own_words_is_none() {
        let said = "<task-notification><tool-use-id>toolu_1</tool-use-id><status>completed</status><summary>(exit code 0)</summary></task-notification>";
        let quoted = json!({
            "type": "queue-operation", "operation": "enqueue", "content": format!("look: {said}"),
        });
        for line in [
            json!({ "type": "assistant", "message": { "content": said } }).to_string(),
            quoted.to_string(),
            line("remove", "completed", "Run tests\" completed (exit code 0)"),
        ] {
            assert_eq!(background_end(&line, "toolu_1"), None, "{line}");
        }
    }
}
