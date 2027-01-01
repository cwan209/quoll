//! Calling the person: once per thing, with what was found out about it. Something serious does not
//! wait for that: after three minutes the card is there, and is filled in when the rest is known.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use captain_core::domains::lookouts::{Lookout, Seen, Sighting, SightingState};
use captain_protocol::{AskReason, CaptainError, ErrorCode};

use super::looking::Looker;
use super::triage::Triage;

const CALLS_WITHIN: Duration = Duration::from_secs(3 * 60);

/// Whether the person still has to hear of it.
fn untold(s: &Sighting) -> bool {
    s.seen.state == SightingState::Called
        && !s.seen.earlier
        && s.seen.over_at.is_none()
        && s.seen.ask_id.is_none()
}

impl Looker {
    /// Start calling for what is new since the last look, or was cut off by a restart.
    pub(super) fn call(self: &Arc<Self>, l: &Lookout, all: &[Sighting]) {
        for s in all.iter().filter(|s| untold(s)) {
            let mut busy = self.calling.lock().unwrap_or_else(PoisonError::into_inner);
            if !busy.insert(s.id.clone()) {
                continue;
            }
            let (me, l, s) = (Arc::clone(self), l.clone(), s.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = me.rt.shutdown.cancelled() => return,
                    done = me.call_for(&l, &s) => if let Err(e) = done {
                        tracing::warn!(error = %e, id = l.id, "a lookout could not call");
                    },
                }
                me.calling
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&s.id);
            });
        }
    }

    async fn call_for(&self, l: &Lookout, s: &Sighting) -> Result<(), CaptainError> {
        let finding = self.find_out(l, s);
        tokio::pin!(finding);
        let found = tokio::time::timeout(CALLS_WITHIN, &mut finding).await;
        let in_time = found.is_ok();
        let found = found.ok().flatten();
        let Some(now) = self.still(l, s)? else {
            return Ok(());
        };
        if !untold(&now) {
            return Ok(());
        }
        let headline = found.as_ref().map_or(&now.seen.title, |t| &t.headline);
        let body = format!("{}: {headline}", l.name);
        let ask_id = self.card(AskReason::LookoutCalls, body)?;
        self.fill_in(l, &now, Some(ask_id), found)?;
        if !in_time
            && let Some(found) = finding.await
            && let Some(now) = self.still(l, s)?
        {
            self.fill_in(l, &now, None, Some(found))?;
        }
        Ok(())
    }

    /// As it is by now, unless the lookout is off or gone.
    fn still(&self, l: &Lookout, s: &Sighting) -> Result<Option<Sighting>, CaptainError> {
        match self.get(&l.id) {
            Ok(now) if now.lookout.on => {
                Ok(now.sightings.into_iter().find(|other| other.id == s.id))
            }
            Ok(_) => Ok(None),
            Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn fill_in(
        &self,
        l: &Lookout,
        s: &Sighting,
        ask_id: Option<String>,
        found: Option<Triage>,
    ) -> Result<(), CaptainError> {
        let triage = found.and_then(|t| serde_json::to_value(t).ok());
        let seen = Seen {
            ask_id: ask_id.or_else(|| s.seen.ask_id.clone()),
            triage: triage.or_else(|| s.seen.triage.clone()),
            ..s.seen.clone()
        };
        self.store
            .command_as("system", |c, ctx| c.lookout_saw(ctx, &l.id, &[seen]))
            .map(drop)
    }
}
