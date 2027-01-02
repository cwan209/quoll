//! `capi hook PreToolUse --refuse <rules> …`: the one hook that every call of a Codex agent passes.
//! It can only refuse: Codex takes a yes for a fault of the hook ("unsupported
//! permissionDecision:allow", 0.180.0), so a yes is silence.

use serde_json::Value;

use super::{hook_bash, hook_mcp, hook_refuse};

/// What follows the event's name.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Rules<'a> {
    /// The file with the commands that are always refused.
    file: &'a str,
    /// `--mcp-reads-only`: nobody judges what the person's MCP servers change, so it is refused.
    mcp_reads_only: bool,
    /// `--asks`: the daemon hears of such a change first, and may ask the person.
    asks: bool,
    /// `--own <names>`: the run's own servers, which the connectors' proxy guards.
    own: Vec<&'a str>,
    /// `--chat`, `--chat-free`: the chat agent's commands have rules of their own (`hook_bash.rs`);
    /// `Some(true)` where it does small things itself.
    chat: Option<bool>,
}

/// `None` for the hook of another agent.
pub(super) fn rules(args: &[String]) -> Option<Rules<'_>> {
    let mut words = args.iter().skip(1).map(String::as_str);
    words.next().filter(|w| *w == "--refuse")?;
    let mut out = Rules {
        file: words.next().unwrap_or_default(),
        ..Rules::default()
    };
    while let Some(word) = words.next() {
        match word {
            "--mcp-reads-only" => out.mcp_reads_only = true,
            "--asks" => out.asks = true,
            "--chat" => out.chat = Some(false),
            "--chat-free" => out.chat = Some(true),
            "--own" => out.own = words.next().unwrap_or_default().split(',').collect(),
            _ => {}
        }
    }
    Some(out)
}

impl Rules<'_> {
    /// Whether the call goes to one of the run's own servers.
    pub(super) fn is_own(&self, payload: &Value) -> bool {
        server(payload).is_some_and(|s| self.own.contains(&s))
    }

    /// What no yes lifts.
    pub(super) fn never(&self, payload: &Value) -> Option<String> {
        let chats = self.chat.and_then(|free| hook_bash::output(payload, free));
        chats.or_else(|| hook_refuse::output(payload, self.file))
    }

    /// Whether the daemon has a say in the call.
    pub(super) fn to_ask(&self, payload: &Value) -> bool {
        self.asks && hook_mcp::refused(payload).is_some()
    }

    /// Where the daemon left the call to this role's own rule.
    pub(super) fn unasked(&self, payload: &Value) -> Option<String> {
        (self.mcp_reads_only && !self.is_own(payload))
            .then(|| hook_mcp::refused(payload))
            .flatten()
    }
}

fn server(payload: &Value) -> Option<&str> {
    let name = payload.get("tool_name")?.as_str()?;
    Some(name.strip_prefix("mcp__")?.split_once("__")?.0)
}

/// The daemon's answer as Codex understands it.
pub(super) fn answer(reply: &str) -> Option<&str> {
    let said: Value = serde_json::from_str(reply).ok()?;
    let yes = said.pointer("/hookSpecificOutput/permissionDecision")? == "allow";
    (!yes).then_some(reply)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn args(words: &str) -> Vec<String> {
        words.split(' ').map(str::to_owned).collect()
    }

    fn call(tool: &str) -> Value {
        json!({ "tool_name": tool, "tool_input": {} })
    }

    #[test]
    fn quolls_own_servers_are_left_to_their_proxy() {
        let args =
            args("PreToolUse --refuse /r/deny.json --mcp-reads-only --asks --own jira,quoll_db");
        let r = rules(&args).unwrap();
        assert_eq!(r.file, "/r/deny.json");
        let (own, theirs) = (call("mcp__jira__create_issue"), call("mcp__notes__create"));
        assert!(r.is_own(&own) && !r.is_own(&theirs));
        assert!(r.to_ask(&own) && r.to_ask(&theirs));
        assert!(!r.to_ask(&call("mcp__jira__get_issue")) && !r.to_ask(&call("Bash")));
        assert_eq!(r.unasked(&own), None);
        assert!(r.unasked(&theirs).is_some());
        assert_eq!(r.unasked(&call("mcp__notes__search")), None);
    }

    #[test]
    fn without_the_flags_every_server_runs_and_nobody_is_asked() {
        let args = args("PreToolUse --refuse /r/deny.json");
        let r = rules(&args).unwrap();
        let theirs = call("mcp__notes__create");
        assert!(!r.to_ask(&theirs) && r.unasked(&theirs).is_none());
        assert_eq!(
            rules(&["PreToolUse".to_owned(), "--starts".to_owned()]),
            None
        );
    }

    #[test]
    fn the_chat_keeps_its_own_rules_for_commands() {
        let bash = |cmd: &str| json!({ "tool_name": "Bash", "tool_input": { "command": cmd } });
        let no = |words: &str, cmd: &str| {
            let args = args(&format!("PreToolUse --refuse /none {words}"));
            rules(&args).unwrap().never(&bash(cmd)).unwrap_or_default()
        };
        assert!(no("--chat", "make build").contains("you coordinate"));
        assert!(no("--chat-free", "gh pr merge 5").contains("capi captain pr merge"));
        assert!(!no("--chat-free", "make build").contains("you coordinate"));
    }

    #[test]
    fn a_yes_is_silence() {
        let says = |word: &str| {
            json!({ "hookSpecificOutput": { "permissionDecision": word } }).to_string()
        };
        assert_eq!(answer(&says("allow")), None);
        assert_eq!(answer(&says("deny")), Some(says("deny").as_str()));
    }
}
