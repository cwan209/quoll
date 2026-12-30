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
