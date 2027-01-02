//! Which session has which instructions.

use captain_core::Run;

use super::Captain;
use crate::domains::captain::prompt_rev::{changed_note, prompt_mark, read_seen, write_seen};

impl Captain {
    /// A fresh session starts with the current instructions; a resumed one keeps those it started
    /// with, so it is handed the current text with its next input when they differ.
    pub(super) async fn track_prompt(
        &self,
        run: &Run,
        session: &str,
        policy: &captain_adapters::RunPolicy,
        resumed: bool,
    ) {
        let Ok(agent) = self.runs.adapter(&run.adapter) else {
            return;
        };
        let agent = agent.as_ref();
        let mark = prompt_mark(agent, policy);
        if !resumed {
            write_seen(&self.opts.home, session, &mark).await;
            self.lock().prompt_pending = None;
            return;
        }
        let seen = read_seen(&self.opts.home)
            .await
            .and_then(|(of, had)| (of == session).then_some(had));
        let pending = (seen.as_ref() != Some(&mark)).then(|| {
            let note = changed_note(agent, policy, seen.as_deref());
            (session.to_owned(), mark, note)
        });
        self.lock().prompt_pending = pending;
    }

    /// Codex names a session itself, once it is there; what was written down for it stands under the
    /// name Quoll gave it. Left so, the second message would bring all of the instructions again.
    pub(super) fn session_named(&self, had: String, now: String) {
        if had == now {
            return;
        }
        let digest = {
            let st = self.lock();
            let hash = st.digest_seen.strip_prefix(&format!("{had}|"));
            hash.map(|h| (h.to_owned(), String::new()))
        };
        self.digest_given(digest.as_ref(), Some(&now));
        let home = self.opts.home.clone();
        tokio::spawn(async move {
            if let Some((of, hash)) = read_seen(&home).await
                && of == had
            {
                write_seen(&home, &now, &hash).await;
            }
        });
    }
}
