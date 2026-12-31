//! An agent changes something in a service of the person's through an MCP tool (a Jira ticket). A
//! worker's auto mode refused that and told only the worker, which then asked the person to file the
//! ticket by hand; leaders and the chat agent were refused every time (Luke 12/30). Now the person
//! gets one card with the call, and after their yes the agent makes it.
//!
//! A connector of Quoll's own runs what its settings approve; for the rest the card's yes goes to its
//! proxy as well.
//!
//! What auto mode lets an agent do needs no card. When it refuses a call, Claude waits for this hook, so
//! the card comes then; told only that it may try again, real agents did not (4 of 4, 12/30).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use captain_adapters::outside_writes::{OutsideWrite, WriteStage};
use captain_adapters::{AgentEvent, ApprovalDecision, Approvals, Origin, RawSignal};
use captain_core::domains::asks::{DecideParams, Decision};
use captain_core::{Run, RunRole};
use captain_protocol::HOOK_OWN_SERVER;
use tokio_util::sync::CancellationToken;

use super::super::params::SignalParams;
use super::{Runs, lock};
use crate::domains::proc::{self, Spec};
use crate::domains::runs::agent_setup::AgentConfig;
use crate::domains::text::clip;

const ANSWERS_IN: Duration = Duration::from_secs(15);
/// An agent that makes the call again by itself needs no message.
const TRIES_AGAIN_IN: Duration = Duration::from_secs(15);
const NOBODY: &str = "Not run: the person has not decided about this call. Do not try it another way; go on without it and say that it is open.";
const STOPS: &str = "Not run: Quoll stopped before the person decided about this call. That is no refusal: make exactly the same call again when you go on.";
const WROTE_INSTEAD: &str = "Not run yet: the person wrote you a message instead of deciding on the card. Read it first. If they still want this, make the call again.";

/// What the daemon knows of one run's calls.
#[derive(Default)]
pub(super) struct Known {
    /// Refused calls the person allowed since: the agent makes them again.
    allowed: HashSet<String>,
    /// Calls with the person's yes, which the agent's own rules may ask about once more.
    agreed: HashSet<String>,
    /// The agent knows that rules no yes lifts keep Quoll from asking.
    told_of_rules: bool,
}

/// A rule about something else keeps the card away too, and nobody could tell (real Claude, 12/30).
fn no_card(rules: Option<&[String]>) -> String {
    let which = rules.map_or_else(
        || "Quoll could not read the rules of auto mode".to_owned(),
        |r| {
            let each: Vec<String> = r.iter().map(|t| format!("- {}", clip(t, 200))).collect();
            format!(
                "the person's settings have rules under `autoMode.hard_deny`, which no yes lifts:\n{}\nClaude Code does not say which rule refused a call",
                each.join("\n")
            )
        },
    );
    format!(
        "[Quoll] Quoll shows the person no card for such a call: {which}. Do not try it another way. When you report that it was not done, say this reason, and that only a change of these settings (`claude auto-mode config` shows them) brings the card."
    )
}

/// What an agent hears of a refused call that is not allowed now. That nobody decided is no "no" of
/// the person's: the chat agent was told both in one sentence (hourly run, 12/31).
fn not_allowed(tool: &str, said: Option<&str>) -> String {
    let what = match said {
        None => "They did not allow it: leave it, and say so in your report.".to_owned(),
        Some(m) if [NOBODY, STOPS, WROTE_INSTEAD].contains(&m) => m.to_owned(),
        Some(m) => format!("Their decision is no: {m}"),
    };
    format!("[Quoll] Your call of {tool} was refused, and the person was asked about it. {what}")
}

impl Runs {
    /// The hook's reply about such a call; the outer `None`: the signal is about something else.
    pub(in super::super) async fn outside_write(
        self: &Arc<Self>,
        run_id: &str,
        p: &SignalParams,
        gone: &CancellationToken,
    ) -> Option<Option<String>> {
        let run = self.get(run_id).ok()?;
        let adapter = self.adapter(&run.adapter).ok()?;
        if adapter.capabilities().approvals != Approvals::Decide {
            return None;
        }
        let write = adapter.outside_write(&p.event, &p.payload)?;
        let yes = ApprovalDecision {
            allow: true,
            message: None,
        };
        let mine = |st: &mut super::State, f: fn(&mut Known) -> &mut HashSet<String>, key: &str| {
            st.outside.get_mut(run_id).is_some_and(|k| f(k).remove(key))
        };
        match write.stage {
            WriteStage::Refused => {
                if self.answers_in_terminal(&run) || self.hard_rules_hold(&run).await {
                    return Some(None);
                }
                let decided = self.ask_about(run_id, p, gone).await;
                // The agent goes on after the restart: told of a no that nobody said, it would
                // leave the ticket.
                if !decided.allow && self.rt.shutdown.is_cancelled() {
                    return Some(None);
                }
                self.tell_after_refusal(run_id, &write, &decided);
                Some(adapter.outside_write_reply(write.stage, &decided))
            }
            WriteStage::NeedsYes => {
                let agreed = mine(&mut lock(&self.st), |k| &mut k.agreed, &write.call);
                agreed.then(|| adapter.outside_write_reply(write.stage, &yes))
            }
            WriteStage::Wants => {
                if mine(&mut lock(&self.st), |k| &mut k.allowed, &write.call) {
                    self.agreed(run_id, write.call);
                    return Some(adapter.outside_write_reply(write.stage, &yes));
                }
                let (server, tool) = (write.server.as_str(), write.name.as_str());
                let args = p.payload.get("tool_input");
                let proxy = self.mcp_proxy.get();
                let by_proxy = proxy.is_some_and(|c| c.wants_yes(run.role, server, tool, args));
                let own = p.payload.get(HOOK_OWN_SERVER) == Some(&true.into());
                let each = self.asks_each_time(&run) && !own;
                if !(by_proxy || each)
                    || self.answers_in_terminal(&run)
                    || self.hard_rules_hold(&run).await
                {
                    return Some(None);
                }
                let decided = self.ask_about(run_id, p, gone).await;
                if decided.allow {
                    if by_proxy && let Some(c) = proxy {
                        c.let_through(run_id, server, tool, args);
                    }
                    self.agreed(run_id, write.call);
                }
                Some(adapter.outside_write_reply(write.stage, &decided))
            }
        }
    }

    fn agreed(&self, run_id: &str, call: String) {
        let mut st = lock(&self.st);
        let known = st.outside.entry(run_id.to_owned()).or_default();
        known.agreed.insert(call);
    }

    /// Claude tells the agent of a refusal without the person's decision.
    fn tell_after_refusal(
        self: &Arc<Self>,
        run_id: &str,
        write: &OutsideWrite,
        decided: &ApprovalDecision,
    ) {
        let (me, id, call) = (Arc::clone(self), run_id.to_owned(), write.call.clone());
        let text = if decided.allow {
            let mut st = lock(&self.st);
            let known = st.outside.entry(run_id.to_owned()).or_default();
            known.allowed.insert(call.clone());
            format!(
                "[Quoll] The person allowed your call of {} that was refused. Make exactly the same call again now, word for word: it runs this time.",
                write.tool
            )
        } else {
            not_allowed(&write.tool, decided.message.as_deref())
        };
        let allowed = decided.allow;
        tokio::spawn(async move {
            if allowed {
                tokio::time::sleep(TRIES_AGAIN_IN).await;
                let known = |st: &super::State| {
                    st.outside
                        .get(&id)
                        .is_some_and(|k| k.allowed.contains(&call))
                };
                if !known(&lock(&me.st)) {
                    return;
                }
            }
            if let Err(e) = me.send_to_run(&id, &text, Origin::System).await {
                tracing::warn!(run_id = id, error = %e, "the person's decision did not reach the agent");
            }
        });
    }

    /// Whether each call is a card, without auto mode's word first. A session about a finished task is
    /// there to answer, not to change something.
    fn asks_each_time(&self, run: &Run) -> bool {
        let free = || AgentConfig::load(&self.opts.home).leaves_writes_to_auto(run.role);
        self.is_follow_up(&run.id) || (run.role != RunRole::Worker && !free())
    }

    /// Not told apart from other refusals by the agent, so any such rule counts; and so does an
    /// answer that does not come.
    async fn hard_rules_hold(self: &Arc<Self>, run: &Run) -> bool {
        let rules = self.adapter(&run.adapter).ok().and_then(|a| a.hard_rules());
        let Some(rules) = rules else { return false };
        let path = self.opts.agent_paths.get(&run.adapter);
        let ask = async |args: &[&str]| {
            let spec = Spec {
                program: path.map_or(rules.program, String::as_str),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                cwd: Some(Path::new(&run.cwd)),
                env: self.opts.host_env.clone(),
                timeout: ANSWERS_IN,
                ..Spec::default()
            };
            proc::run(spec).await.stdout
        };
        let (now, built_in) = tokio::join!(ask(rules.now), ask(rules.built_in));
        let added = (rules.added)(&now, &built_in);
        if added.as_ref().is_some_and(Vec::is_empty) {
            return false;
        }
        tracing::info!(run = run.id, "no card: rules that no yes lifts");
        let first = {
            let mut st = lock(&self.st);
            let known = st.outside.entry(run.id.clone()).or_default();
            !std::mem::replace(&mut known.told_of_rules, true)
        };
        if first {
            let text = no_card(added.as_deref());
            if let Err(e) = self.send_to_run(&run.id, &text, Origin::System).await {
                tracing::warn!(run_id = run.id, error = %e, "the agent does not know why there is no card");
            }
        }
        true
    }

    async fn ask_about(
        &self,
        run_id: &str,
        p: &SignalParams,
        gone: &CancellationToken,
    ) -> ApprovalDecision {
        let raw = RawSignal::Hook {
            name: "PermissionRequest".to_owned(),
            data: p.payload.clone(),
        };
        let events = self.ingest(run_id, &raw, Some(p.at.clone()));
        let request = events.iter().find_map(|e| match e {
            AgentEvent::NeedsApproval { request_id, .. } => Some(request_id.as_str()),
            _ => None,
        });
        let decided = match request {
            Some(id) => {
                let decided = self.decision(run_id, id, None, gone.clone()).await;
                // The agent hears no: no dialog of its own stands behind the card.
                if decided.is_none() {
                    self.close_unanswered(run_id, id);
                }
                decided
            }
            None => None,
        };
        decided.unwrap_or_else(|| {
            let stops = self.rt.shutdown.is_cancelled();
            ApprovalDecision {
                allow: false,
                message: Some(if stops { STOPS } else { NOBODY }.to_owned()),
            }
        })
    }

    fn close_unanswered(&self, run_id: &str, request_id: &str) {
        let open = self
            .store
            .query(|c| c.ask_open_permission(run_id, request_id));
        if let Ok(Some(ask)) = open {
            self.dismiss(&ask.id, "nobody decided in time; the agent was refused");
        }
    }

    /// The person writes to an agent that waits for them at a card: it would hear them only once
    /// they had decided, and the chat stood silent.
    pub fn person_writes(&self, run_id: &str) {
        let open = self
            .store
            .query(|c| c.ask_open_permissions_of_run(run_id))
            .unwrap_or_default();
        for waiting in open {
            if !self.is_awaiting_approval(&waiting.ask.id) {
                continue;
            }
            let p = DecideParams {
                id: waiting.ask.id,
                decision: Decision::Deny,
                message: Some(WROTE_INSTEAD.to_owned()),
                scope: None,
            };
            if let Err(e) = self
                .store
                .command_as("system", |c, ctx| c.ask_decide(ctx, &p))
            {
                tracing::warn!(run_id, error = %e, "could not close the card the person wrote past");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_decision_is_not_called_a_no() {
        assert!(not_allowed("t", Some("later")).ends_with("Their decision is no: later"));
        for nobody in [NOBODY, STOPS, WROTE_INSTEAD] {
            let said = not_allowed("t", Some(nobody));
            assert!(
                said.ends_with(nobody) && !said.contains("decision is no"),
                "{said}"
            );
        }
    }

    #[test]
    fn the_rules_that_keep_the_card_away_are_named() {
        let named = no_card(Some(&["Payroll: never touch it".to_owned()]));
        assert!(named.contains("- Payroll: never touch it\n"), "{named}");
        assert!(no_card(None).contains("could not read"));
    }
}
