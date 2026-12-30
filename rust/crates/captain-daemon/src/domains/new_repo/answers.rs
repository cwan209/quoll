//! The person's answer on "New GitHub repository" takes GitHub and a push, and the card is gone at
//! once. Quoll stopped in those seconds, nobody made the repository and the agent heard nothing;
//! with the network away it was given up at once (exploratory test, 12/30). So an answer is in
//! `new-repo-answers.json` until it was acted on, with whether the agent knows that it waits.

use std::iter::repeat;
use std::sync::Arc;
use std::time::Duration;

use captain_core::AskState;

use super::NewRepos;
use super::remote::parse;
use crate::domains::git::ship::{PAUSES, is_offline};

/// Between two tries once those of `PAUSES` did not help.
const LATER: Duration = Duration::from_secs(5 * 60);

impl NewRepos {
    pub(super) fn act_on_answers(self: &Arc<Self>, ids: Vec<String>) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            for id in ids {
                me.act_on(&id).await;
                // A stopping daemon is refused git, its store and agents: the next one tries again.
                if me.rt.shutdown.is_cancelled() {
                    return;
                }
                me.answers.forget(&id);
            }
        });
    }

    async fn act_on(&self, id: &str) {
        // Else it is gone, with its task.
        let Ok(got) = self.store.query(|c| c.ask_get(id)) else {
            return;
        };
        let ask = got.ask;
        let Some(g) = parse(&ask).filter(|_| ask.state == AskState::Answered) else {
            return;
        };
        for pause in PAUSES.into_iter().chain(repeat(LATER)) {
            let out = self.outcome(&ask, &g).await;
            if self.rt.shutdown.is_cancelled() {
                return;
            }
            let why = match out {
                Ok(done) => return self.tell(&ask, &g, &done).await,
                Err(why) => why,
            };
            if !is_offline(&why) {
                let failed = format!("The user allowed it, but it failed: {why}.");
                return self.tell(&ask, &g, &failed).await;
            }
            if self.answers.get(id) == Some(false) {
                self.answers.set(id, true);
                let waits = format!(
                    "The user allowed it, but GitHub could not be reached: {why}. Quoll tries again by itself and tells you once it is there; do not ask again."
                );
                self.tell(&ask, &g, &waits).await;
            }
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(pause) => {}
            }
        }
    }
}
