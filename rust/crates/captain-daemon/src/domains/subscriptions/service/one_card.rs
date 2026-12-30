//! One card for all that people wrote on a pull request (Luke, 12/30: three cards for one).

use captain_core::Ask;
use captain_protocol::{CaptainError, pr_card};

use super::{Subscriptions, event_ask};

impl Subscriptions {
    /// Files the card `body` by `author`. A comment joins the open card about the same pull request:
    /// a new card with all of them takes its place, so that the person hears of it.
    pub(super) fn one_card(
        &self,
        task_id: Option<&str>,
        author: &str,
        body: String,
    ) -> Result<(), CaptainError> {
        let mut before: Option<(Ask, String)> = None;
        if !pr_card::comments(&body).is_empty() {
            before = self.open_user_asks()?.into_iter().find_map(|a| {
                let same = a.author == author && a.task_id.as_deref() == task_id;
                let all = pr_card::joined(&a.body, &body).filter(|_| same)?;
                Some((a, all))
            });
        }
        let (old, body) = before.map_or((None, body), |(a, all)| (Some(a), all));
        let p = event_ask(body, task_id.map(str::to_owned));
        self.store
            .command_as(author, |c, ctx| c.ask_create(ctx, &p))?;
        // Last: stopped in between, a comment stands on two cards and not on none.
        old.map_or(Ok(()), |a| {
            self.dismiss(&a.id, "on one card with the newer comment".to_owned())
        })
    }
}
