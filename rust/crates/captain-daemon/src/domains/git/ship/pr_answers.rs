//! What the person answers on a card about a finished task's PR (`mend_card.rs`) takes GitHub, git and
//! an agent, and the card is gone at once. With the network away, or Quoll stopped in those seconds,
//! nothing was done and nobody was told (exploratory test, 12/30). So an answer is in
//! `pr-answers.json` until it was acted on.

use std::iter::repeat;
use std::sync::Arc;

use captain_core::Ask;
use captain_protocol::ErrorCode;

use super::mend_card::is_ours;
use super::offline::{BEHIND_THE_CARD, PAUSES};
use super::{ShipTrees, is_offline};
use crate::runtime::Phase;

impl ShipTrees {
    /// The answered ones among `asks` that are such cards, kept from now on.
    pub(super) fn kept_answers(&self, asks: &[String]) -> Vec<Ask> {
        let ours: Vec<Ask> = (asks.iter())
            .filter_map(|id| self.store.query(|c| c.ask_get(id)).ok())
            .map(|got| got.ask)
            .filter(is_ours)
            .collect();
        self.answers.update(|m| {
            for a in &ours {
                m.insert(a.id.clone(), a.answered_at.clone().unwrap_or_default());
            }
        });
        ours
    }

    /// Those that the last daemon did not get to, oldest first.
    pub(super) async fn finish_pr_answers(self: Arc<Self>) {
        let mut left: Vec<(String, String)> = self.answers.all().into_iter().collect();
        left.sort_by(|a, b| a.1.cmp(&b.1));
        // Agents start only then.
        let mut phase = self.rt.watch_phase();
        let _ = phase.wait_for(|p| *p != Phase::Starting).await;
        for (id, _) in left {
            match self.store.query(|c| c.ask_get(&id)) {
                Ok(got) => {
                    tokio::spawn(Arc::clone(&self).do_as_told(got.ask));
                }
                // Gone with its task.
                Err(e) if e.body.code == ErrorCode::NotFound => self.answers.forget(&id),
                Err(_) => {}
            }
        }
    }

    /// Until it is done, however long the network is away.
    pub(super) async fn do_as_told(self: Arc<Self>, ask: Ask) {
        for pause in PAUSES.into_iter().chain(repeat(BEHIND_THE_CARD)) {
            let out = Box::pin(self.act_on(&ask)).await;
            // A stopping daemon is refused git, its store and agents: the next one tries again.
            if self.rt.shutdown.is_cancelled() {
                return;
            }
            match out {
                Err(e) if is_offline(&e.body.message) => {
                    tracing::info!(ask = ask.id, error = %e, "an answer about a PR waits for the network");
                }
                out => {
                    if let Err(e) = out {
                        tracing::error!(ask = ask.id, error = %e, "an answer about a PR was not acted on");
                    }
                    return self.answers.forget(&ask.id);
                }
            }
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(pause) => {}
            }
        }
    }
}
