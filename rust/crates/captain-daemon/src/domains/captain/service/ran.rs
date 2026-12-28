//! `captain.ran` (1.97): the person ran a command from Quoll's message, and Quoll goes on with what
//! came of it. Before, they had to write "I've pushed, raise the PR then" (Luke 12/28).
//!
//! It is the daemon's message, not the person's: the output may hold anybody's words, and an order
//! on a PR is only looked for in what the person wrote (`pr_words`).

use captain_core::Origin;
use captain_protocol::CaptainError;
use captain_protocol::ran::Ran;

use super::{Captain, Pending};
use crate::run_control::SendOutcome;

impl Captain {
    pub async fn ran(&self, ran: &Ran) -> Result<SendOutcome, CaptainError> {
        let _g = self.serial.lock().await;
        let p = Pending {
            origin: Origin::System,
            text: ran.message(),
        };
        if self.held_for_person() {
            self.lock().backlog.push(p);
            return Ok(SendOutcome::Queued);
        }
        self.deliver(p).await.map(|(_, _, outcome)| outcome)
    }
}
