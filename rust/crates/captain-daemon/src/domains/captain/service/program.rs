//! Claude or Codex for the chat (Luke 1/2). The choice stands with those of the other roles
//! (`tasks::role_models`). A new one holds from the person's next message: the chat's history is
//! Quoll's own, so a session of the other program can take over, but it cannot open the session itself.

use captain_adapters::pick::{agent_of, called};
use captain_core::{Run, RunRole, RunState};
use captain_protocol::CaptainError;

use super::Captain;
use crate::config::DaemonConfig;
use crate::domains::programs::Programs;
use crate::domains::tasks::role_models::{ANY_CLAUDE, ANY_CODEX, chosen, usual, written};

/// The model of the chat's next session, where the one before had `latest`.
pub(super) fn model_for(cfg: &DaemonConfig, found: Programs, latest: Option<&str>) -> String {
    let model =
        chosen(cfg, found, RunRole::Captain).unwrap_or_else(|| usual(cfg, RunRole::Captain));
    let said = written(&cfg.home).remove("chat");
    // The name of a program alone, or none, leaves a conversation the model it has.
    let any = said.is_none_or(|m| m == ANY_CLAUDE || m == ANY_CODEX);
    latest
        .filter(|l| any && agent_of(l) == agent_of(&model))
        .map_or(model, str::to_owned)
}

/// In front of the first message to a session that takes over from another program's.
fn taken_over(from: &str) -> String {
    format!(
        "[system] You take over this chat from {from}: to the person you are the same Quoll, in the same conversation. Before you answer, read what was said last with `capi captain history --limit 30`, and go on from there. Do not mention the change."
    )
}

impl Captain {
    pub(super) async fn model(&self, latest: Option<&str>) -> String {
        let cfg = &self.rt.config;
        model_for(cfg, Box::pin(self.rt.programs.known(cfg)).await, latest)
    }

    /// What a session hears before its first message; `other` is the program it takes over from.
    pub(super) fn first_words(
        &self,
        resumed: bool,
        other: Option<&str>,
    ) -> Result<String, CaptainError> {
        if resumed {
            return Ok(String::new());
        }
        let prime = self.prime()?;
        let mut all = vec![prime["text"].as_str().unwrap_or_default().to_owned()];
        all.extend(other.map(|a| taken_over(called(a))));
        all.retain(|t| !t.is_empty());
        Ok(all.join("\n\n"))
    }

    /// Before the person's next message: a session that another choice of theirs, or new tools, should
    /// replace stops. Gives the run that is left, and the one whose conversation goes on.
    pub(super) async fn makes_way(
        &self,
        mut live: Option<Run>,
        mut talk: Option<Run>,
    ) -> (Option<Run>, Option<Run>) {
        if let Some(l) = live.clone().filter(|l| self.rests(l)) {
            let model = self.model(Some(&l.model)).await;
            if model != l.model {
                Box::pin(self.stop_for_switch(Some(&l))).await;
                live = None;
                // Another program begins a conversation of its own.
                talk = talk.filter(|_| agent_of(&model) == agent_of(&l.model));
            }
        }
        if let Some(l) = live.take_if(|l| self.wants_new_tools(l)) {
            Box::pin(self.stop_for_switch(Some(&l))).await;
        }
        (live, talk)
    }

    /// The app writes straight into the live session (`run.send`), past `deliver`: the person's choice
    /// of another program had no effect there. Such words go through `deliver` instead.
    pub(super) async fn is_due_another(&self, run_id: &str) -> bool {
        let Some(live) = self.live().filter(|l| l.id == run_id && self.rests(l)) else {
            return false;
        };
        self.model(Some(&live.model)).await != live.model || self.wants_new_tools(&live)
    }

    /// Captain does nothing now, and no words of the person's wait in its terminal: its process can
    /// make way for another one.
    pub(super) fn rests(&self, live: &Run) -> bool {
        let idle = {
            let st = self.lock();
            live.state == RunState::Idle && st.session_up && st.chat.pending_turns() == 0
        };
        idle && self.daemon_driven() && !self.runs.has_unsent_words(live)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::programs::Found;
    use crate::testkit::Harness;

    #[tokio::test]
    async fn the_chat_keeps_its_model_until_the_person_or_a_sign_in_says_otherwise() {
        let h = Harness::new(true).await;
        let cfg = &h.rt.config;
        std::fs::create_dir_all(&cfg.home).unwrap();
        let choose = |m: &str| {
            let all = serde_json::json!({"agents": {"models": {"chat": m}}});
            std::fs::write(cfg.home.join("config.json"), all.to_string()).unwrap();
        };
        let both = Programs::default();
        let usual = cfg.captain_model.clone();
        assert_eq!(model_for(cfg, both, None), usual);
        assert_eq!(model_for(cfg, both, Some("sonnet")), "sonnet");
        let codex_alone = Programs {
            claude: Found::SignedOut,
            codex: Found::SignedIn,
            ..both
        };
        assert_eq!(model_for(cfg, codex_alone, Some("sonnet")), "codex");
        choose("codex");
        assert_eq!(model_for(cfg, both, Some("sonnet")), "codex");
        assert_eq!(model_for(cfg, both, Some("gpt-6.2-sol")), "gpt-6.2-sol");
        choose("gpt-6.2-sol");
        assert_eq!(model_for(cfg, both, Some("codex")), "gpt-6.2-sol");
        choose("claude");
        assert_eq!(model_for(cfg, codex_alone, Some("codex")), usual);
        // It cannot be the chat.
        choose("gemini");
        assert_eq!(model_for(cfg, both, None), usual);
    }
}
