//! What the person writes while an order on a PR is looked at: a "等等，先别合" from that time stood in the chat
//! above the line that said it was merged.

use captain_protocol::{CaptainError, ErrorCode};

use super::Captain;
use super::pr::spoken;
use super::pr_green::since;

const SPOKE: &str = "Not done: the person wrote something while this was looked at. Read that first, and run this again when it changes nothing.";

impl Captain {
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
