//! Signing in: the only time a lookout's browser has a window. The person closes it, or leaves it on
//! the page that was asked for, and the looking goes on with what it holds.

use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use captain_core::domains::lookouts::{Lookout, One};
use captain_protocol::{CaptainError, ErrorCode};

use super::super::browser::session::Session;
use super::super::browser::start_apart;
use super::looking::Looker;

/// A window that was forgotten does not keep the lookout from looking for longer.
const AT_MOST: Duration = Duration::from_secs(20 * 60);
const SECOND: Duration = Duration::from_secs(1);

impl Looker {
    /// Answers once the window is there.
    pub async fn sign_in(self: &Arc<Self>, id: &str) -> Result<One, CaptainError> {
        // A look that is under way has the profile.
        let turn = self.turn.lock().await;
        let lookout = self.get(id)?.lookout;
        if lookout.script.is_some() || lookout.reported {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                "it opens no page: sign in where its script or job does",
            ));
        }
        if !(self.signing_in.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .insert(lookout.id.clone())
        {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                "its sign-in window is open already",
            ));
        }
        let opened = self.open_window(&lookout).await;
        drop(turn);
        let s = opened.inspect_err(|_| self.signed_in(&lookout.id))?;
        let me = Arc::clone(self);
        let id = lookout.id.clone();
        tokio::spawn(async move {
            me.until_closed(&s).await;
            me.signed_in(&id);
        });
        Ok(One { lookout })
    }

    fn signed_in(&self, id: &str) {
        self.signing_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        self.soon(id);
    }

    async fn open_window(&self, lookout: &Lookout) -> Result<Arc<Session>, CaptainError> {
        let s = start_apart(&self.rt, &lookout.id, true).await?;
        let opened = async {
            let tab = s.new_tab(None, true).await?;
            s.navigate(&tab.id, &lookout.url).await
        }
        .await;
        if let Err(e) = opened {
            s.stop().await;
            return Err(e);
        }
        Ok(s)
    }

    async fn until_closed(&self, s: &Session) {
        let until = Instant::now() + AT_MOST;
        // Chrome on a Mac lives on without a window.
        while s.is_alive() && !s.tabs().is_empty() && Instant::now() < until {
            tokio::select! {
                () = self.rt.shutdown.cancelled() => break,
                () = tokio::time::sleep(SECOND) => {}
            }
            // Each second: closing the last window may end Chrome before anything can be asked.
            let _ = s.keep_sign_ins(self.rt.clock.now_ms()).await;
        }
        s.stop().await;
    }
}
