//! What the person writes while an order on a PR is looked at. The model alone thinks for 6 to 10 seconds,
//! and a "等等，先别合" from that time stood in the chat above the line that said it was merged.

use captain_protocol::{CaptainError, ErrorCode};
use serde_json::Value;

use super::Captain;
use super::pr::{PrOrder, spoken};
use super::pr_green::since;

const SPOKE: &str =
    "Not done: the person wrote something while this was looked at. Read that first.";

/// How often it is looked at from the start before Quoll has to read what they write.
const LOOKS: usize = 3;

impl Captain {
    /// `p` carried out on all they have written by then, not only on what stood there at its start.
    pub(super) async fn carry_out(
        &self,
        caller: Option<&str>,
        p: &PrOrder,
    ) -> Result<Value, CaptainError> {
        let mut last = Err(CaptainError::new(ErrorCode::Conflict, SPOKE));
        for _ in 0..LOOKS {
            last = self.look_and_do(caller, p).await;
            if !last.as_ref().is_err_and(|e| e.body.message == SPOKE) {
                break;
            }
        }
        last
    }

    /// The newest words of the person: a message, or an answer on a card.
    pub(super) fn newest_said(&self) -> Result<Option<String>, CaptainError> {
        let (items, cards) = self.store.query(since)?;
        let typed = items.iter().filter(|m| spoken(m, &items));
        let typed = typed.map(|m| (m.created_at.clone(), m.id.clone()));
        let clicked = cards
            .iter()
            .filter(|a| a.closed_by.as_deref() == Some("user"));
        let clicked = clicked.filter_map(|a| Some((a.answered_at.clone()?, a.id.clone())));
        Ok(typed.chain(clicked).max().map(|(_, id)| id))
    }

    /// An error when they wrote something after `heard`.
    pub(super) fn nothing_new(&self, heard: Option<&String>) -> Result<(), CaptainError> {
        if self.newest_said()?.as_ref() == heard {
            return Ok(());
        }
        Err(CaptainError::new(ErrorCode::Conflict, SPOKE))
    }
}
