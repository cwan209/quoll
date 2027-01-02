//! Claude reads its MCP servers once, when it starts. A connector signed in while Captain was open
//! said it was connected, and Captain had none of its tools until something else restarted it
//! (exploratory test 12/23). So the person's next message starts Captain's session again when it
//! lacks a connector, or a tool allowed since.

use captain_core::{Run, RunRole};

use super::Captain;
pub(super) use crate::domains::runs::service::{Tools, lacks};

impl Captain {
    pub(super) fn tools_now(&self) -> Tools {
        self.runs.connector_tools(RunRole::Captain)
    }

    /// Captain's conversation can go on in a new process now, and that one would have more tools.
    pub(super) fn wants_new_tools(&self, live: &Run) -> bool {
        self.rests(live)
            && lacks(&self.lock().tools.clone(), &self.tools_now())
            && live.session_ref.as_deref().is_some_and(|s| {
                self.store
                    .query(|c| c.captain_session_resumes(s))
                    .unwrap_or_default()
            })
    }
}
