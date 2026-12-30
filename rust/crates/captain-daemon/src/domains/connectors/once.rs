//! The person's yes to one call of a tool that a connector does not run by itself. Until 12/30 such a
//! tool was refused outright (Luke 12/15); an agent that was to file a ticket then handed the person
//! its text instead.
//!
//! The yes is given in Quoll, the call comes to the proxy: a pass carries it over, for this run and
//! exactly these arguments, once.

use std::time::{Duration, Instant};

use captain_protocol::Role;
use captain_protocol::reads::mcp_reads;
use serde_json::Value;

use super::{Connectors, lock};

/// Claude makes the call as soon as the hook answers.
const LASTS: Duration = Duration::from_secs(120);

#[derive(Debug)]
pub(super) struct Pass {
    run_id: String,
    server: String,
    tool: String,
    args: Value,
    until: Instant,
}

/// No arguments are the same as empty ones.
fn plain(args: Option<&Value>) -> Value {
    args.filter(|a| !a.is_null())
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()))
}

impl Connectors {
    /// Whether the proxy would refuse this call for want of the person's yes.
    #[must_use]
    pub fn wants_yes(&self, role: Role, server: &str, tool: &str, args: Option<&Value>) -> bool {
        !mcp_reads(tool, args)
            && self.read_all().iter().any(|c| {
                c.name == server
                    && c.roles.iter().any(|r| r.is(role))
                    && !c.auto_approve.iter().any(|t| t == tool)
            })
    }

    pub fn let_through(&self, run_id: &str, server: &str, tool: &str, args: Option<&Value>) {
        let mut passes = lock(&self.passes);
        passes.retain(|p| p.until > Instant::now());
        passes.push(Pass {
            run_id: run_id.to_owned(),
            server: server.to_owned(),
            tool: tool.to_owned(),
            args: plain(args),
            until: Instant::now() + LASTS,
        });
    }

    /// Uses up the pass for this call, if there is one.
    pub(super) fn has_yes(
        &self,
        run_id: &str,
        server: &str,
        tool: &str,
        args: Option<&Value>,
    ) -> bool {
        let args = plain(args);
        let mut passes = lock(&self.passes);
        passes.retain(|p| p.until > Instant::now());
        let found = passes.iter().position(|p| {
            p.run_id == run_id && p.server == server && p.tool == tool && p.args == args
        });
        found.map(|i| passes.swap_remove(i)).is_some()
    }
}
