//! Claude no longer accepts the sign-in: it expired, or the account has no credit left. Every agent
//! ran into it with a card of its own, new ones started into the same error, and after the sign-in
//! each had to be told to go on (exploratory test, 12/29). It holds everything back and lets it go
//! again as the usage limit does (`limit.rs`).

use captain_adapters::{ErrorKind, pick};
use captain_core::{Ask, Run, RunRole};
use captain_protocol::AskReason;

use super::Runs;

/// How the card starts: how the daemon finds it again, and what the desktop app reads.
pub(super) const LEAD: &str = "Claude does not accept the sign-in or the account";
pub(super) const GO_ON: &str = "Your last turn ended because Claude did not accept the sign-in or the account. It works again now: continue with your task from where you stopped.";

pub(super) fn is_card(a: &Ask) -> bool {
    a.is_for(AskReason::FailedTurn) && a.run_id.is_none() && a.text().starts_with(LEAD)
}

impl Runs {
    /// Whether the error of `run` is every agent's. Not one of another program than most use: a
    /// Codex that is signed out would hold back Claude's agents.
    pub(super) fn all_are_signed_out(&self, run: &Run, kind: ErrorKind) -> bool {
        kind == ErrorKind::Auth
            && self.is_main_program(run)
            // Captain's errors show in its chat, a trial's in its table.
            && run.role != RunRole::Captain
            && run.trial_id.is_none()
            && run.task_id.is_some()
            && !self.is_follow_up(&run.id)
    }

    pub(super) fn is_main_program(&self, run: &Run) -> bool {
        let main = pick::agent_of(&self.rt.config.default_model);
        run.adapter == main && pick::called(main) == "Claude"
    }
}
