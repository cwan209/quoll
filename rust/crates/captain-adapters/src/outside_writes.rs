//! What an agent changes in a service it reaches through an MCP tool of the person's: a Jira ticket,
//! a page. It cannot be taken back and stands there under the person's name, so the person may be
//! asked, once for each call. Refused without a word to them, the agent handed them the ticket's
//! text to file by hand (Luke 12/30).

/// Where such a call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStage {
    /// The agent wants to make it.
    Wants,
    /// The agent's own rules refused it, and only the agent was told.
    Refused,
    /// The agent's own rules want the person's yes.
    NeedsYes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideWrite {
    pub stage: WriteStage,
    pub tool: String,
    /// The tool and exactly what it is given.
    pub call: String,
}

/// How to find out whether the person's settings have rules that no yes lifts. A card's yes runs the
/// call past the agent's own check, those rules included, so with such rules there is no card.
#[derive(Debug, Clone, Copy)]
pub struct HardRules {
    pub program: &'static str,
    /// Prints the rules in force.
    pub now: &'static [&'static str],
    /// Prints those the agent comes with.
    pub built_in: &'static [&'static str],
    /// Whether there are rules in the first output that are not in the second. Unreadable: yes.
    pub added: fn(&str, &str) -> bool,
}
