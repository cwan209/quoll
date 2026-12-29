//! Finished tasks that did not go out while no open card is theirs: another task's card asks for the
//! sign-in, or the person closed it. The app called them done, and nothing said that nobody had them
//! yet (exploratory 215, 12/29).

use captain_core::{Ask, AskState, TaskIntent};
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::locked_out::LockedOut;
use super::no_room::is_no_room;

/// A finished task that waits, and the card that says for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Undelivered {
    pub task_id: String,
    /// It may be another task's, or closed.
    pub ask_id: String,
    /// As a card says it: "Could not push …" or "Pushed …".
    pub why: String,
}

impl ShipTrees {
    /// Not those tried again within the half hour in which nobody is bothered.
    pub(crate) fn held_up(&self) -> Vec<Undelivered> {
        let mut all: Vec<_> = self
            .waits
            .past_quiet()
            .into_iter()
            .filter_map(|(task_id, why)| {
                let ask_id = self.card_about(&task_id, &why).unwrap_or_else(|e| {
                    tracing::warn!(task = task_id, error = %e, "what a task waits for is not known");
                    None
                })?;
                Some(Undelivered {
                    task_id,
                    ask_id,
                    why,
                })
            })
            .collect();
        all.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        all
    }

    /// The card the person has, or else the last one they closed.
    fn card_about(&self, task_id: &str, why: &str) -> Result<Option<String>, CaptainError> {
        let task = self.store.query(|c| c.task_row(task_id))?;
        if task.intent != TaskIntent::Done || task.archived_at.is_some() {
            return Ok(None);
        }
        let mut cards = if let Some(by) = LockedOut::of(why) {
            self.sign_in_cards(&task, &by)?
        } else if is_no_room(why) {
            self.cards_where(super::offline::is_no_room_card)?
        } else {
            let mut own = self.asks_of(&task)?;
            own.retain(super::offline::is_offline_card);
            own
        };
        let known = |a: &Ask| match a.state {
            AskState::Open => true,
            AskState::Dismissed => a.closed_by.as_deref() == Some("user"),
            AskState::Answered => false,
        };
        cards.retain(known);
        let newest = cards
            .into_iter()
            .max_by_key(|a| (a.state == AskState::Open, a.created_at.clone()));
        Ok(newest.map(|a| a.id))
    }
}

#[cfg(test)]
#[path = "undelivered_tests.rs"]
mod tests;
