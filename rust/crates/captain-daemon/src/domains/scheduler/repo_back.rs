//! A repository that could not be used for a while: its disk was not mounted, its folder was moved.
//! Each task whose turn came then left a card, and none began once the repository was there again:
//! the person had to try each by hand (exploratory test, 12/29).

use std::sync::Arc;
use std::time::Duration;

use captain_core::domains::asks::DismissParams;
use captain_core::{Ask, AskListParams, AskState};
use captain_protocol::{AskReason, CaptainError};

use super::Scheduler;
use super::stuck::LEAD;
use crate::domains::git::worktrees::Worktrees;

const EVERY: Duration = Duration::from_secs(5);

impl Scheduler {
    pub(super) async fn watch_repos(self: Arc<Self>) {
        loop {
            tokio::time::sleep(EVERY).await;
            if let Err(err) = self.start_what_has_its_repo_again().await {
                tracing::warn!(error = %err, "could not look for repositories that are back");
            }
        }
    }

    /// Git runs only while there is such a card.
    pub(super) async fn start_what_has_its_repo_again(
        self: &Arc<Self>,
    ) -> Result<(), CaptainError> {
        let Some(trees) = &self.worktrees else {
            return Ok(());
        };
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let mut cards = self.store.query(|c| c.ask_all(&p))?;
        cards.retain(|a| {
            a.is_card(AskReason::StartFailed, LEAD) && Worktrees::is_about_the_repo(&a.body)
        });
        for a in cards {
            let Some(task) = a.task_id.clone() else {
                continue;
            };
            if trees.repo_usable(&task).await {
                self.try_again(a, &task)?;
            }
        }
        Ok(())
    }

    fn try_again(self: &Arc<Self>, card: Ask, task: &str) -> Result<(), CaptainError> {
        self.lock().failed.remove(task);
        self.leaders.lock().failed.remove(task);
        let p = DismissParams {
            id: card.id,
            reason: Some("the repository is back".into()),
        };
        self.store
            .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        tracing::info!(task, "its repository is back: starting it again");
        self.poke();
        Ok(())
    }
}
