//! The cards of a lookout: what it calls for, and that it cannot see. The app draws them from the
//! lookout itself; `body` is for `capi` and for the notification.

use captain_core::domains::asks::DismissParams;
use captain_core::domains::lookouts::{BlindWhy, Lookout};
use captain_core::{AskKind, AskState, CreateAskParams};
use captain_protocol::{AskReason, CaptainError, ErrorCode};

use super::looking::Looker;
use super::page::Unseen;

impl Looker {
    pub(super) fn card(&self, reason: AskReason, body: String) -> Result<String, CaptainError> {
        let p = CreateAskParams {
            body,
            kind: Some(AskKind::Stuck),
            reason: Some(reason),
            route_to: Some("user".into()),
            ..CreateAskParams::default()
        };
        self.store
            .command_as("system", |c, ctx| c.ask_create(ctx, &p))
            .map(|made| made.ask.id)
    }

    pub(super) fn card_blind(
        &self,
        l: &Lookout,
        since: &str,
        u: &Unseen,
    ) -> Result<String, CaptainError> {
        let at = self.rt.clock.as_here(since);
        let what = match u.why {
            BlindWhy::SignIn => "its page wants a sign-in",
            BlindWhy::NotReached => "its page does not load",
            BlindWhy::NotRead => "no model could read its page",
        };
        let body = format!(
            "{} sees nothing since {at}: {what} ({}). Nobody knows what happened there since.",
            l.name, u.detail
        );
        self.card(AskReason::LookoutBlind, body)
    }

    /// The person may have answered or closed it before.
    pub(super) fn close(&self, ask: Option<&str>, why: &str) -> Result<(), CaptainError> {
        let Some(id) = ask else {
            return Ok(());
        };
        let open = self.store.query(|c| c.ask_get(id));
        match open {
            Ok(a) if a.ask.state == AskState::Open => {}
            Ok(_) => return Ok(()),
            Err(e) if e.code() == ErrorCode::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
        let p = DismissParams {
            id: id.to_owned(),
            reason: Some(why.to_owned()),
        };
        self.store
            .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))
            .map(drop)
    }
}
