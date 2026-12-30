//! An agent changes something in a service of the person's through an MCP tool (a Jira ticket). A
//! worker's auto mode refused that and told only the worker, which then asked the person to file the
//! ticket by hand; leaders and the chat agent were refused every time (Luke 12/30). Now the person
//! gets one card with the call, and after their yes the agent makes it.
//!
//! What auto mode lets a worker do needs no card. What it refused is remembered, and the same tool's
//! next call is asked about: Claude says of a refused call only that it may be tried again.

use std::collections::HashSet;

use captain_adapters::outside_writes::WriteStage;
use captain_adapters::{AgentEvent, ApprovalDecision, Approvals, RawSignal};
use captain_core::domains::asks::{DecideParams, Decision};
use captain_core::{Run, RunRole};
use tokio_util::sync::CancellationToken;

use super::super::params::SignalParams;
use super::{Runs, lock};

const NOBODY: &str = "Not run: the person has not decided about this call. Do not try it another way; go on without it and say that it is open.";
const WROTE_INSTEAD: &str = "Not run yet: the person wrote you a message instead of deciding on the card. Read it first. If they still want this, make the call again.";

/// What the daemon knows of one run's calls.
#[derive(Default)]
pub(super) struct Known {
    /// Tools with a call that the agent's own rules refused.
    refused: HashSet<String>,
    /// Calls with the person's yes, which the agent's own rules may ask about once more.
    agreed: HashSet<String>,
}

impl Runs {
    /// The hook's reply about such a call; the outer `None`: the signal is about something else.
    pub(in super::super) async fn outside_write(
        &self,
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
                let mut st = lock(&self.st);
                let known = st.outside.entry(run_id.to_owned()).or_default();
                known.refused.insert(write.tool);
                Some(adapter.outside_write_reply(write.stage, &yes))
            }
            WriteStage::NeedsYes => {
                let agreed = mine(&mut lock(&self.st), |k| &mut k.agreed, &write.call);
                agreed.then(|| adapter.outside_write_reply(write.stage, &yes))
            }
            WriteStage::Wants => {
                let was_refused = mine(&mut lock(&self.st), |k| &mut k.refused, &write.tool);
                if !(was_refused || self.asks_each_time(&run)) || self.answers_in_terminal(&run) {
                    return Some(None);
                }
                let decided = self.ask_about(run_id, p, gone).await;
                if decided.allow {
                    let mut st = lock(&self.st);
                    let known = st.outside.entry(run_id.to_owned()).or_default();
                    known.agreed.insert(write.call);
                }
                Some(adapter.outside_write_reply(write.stage, &decided))
            }
        }
    }

    /// Nobody watches a leader or a session about a finished task, and the chat agent hears of much
    /// that the person never asked for.
    fn asks_each_time(&self, run: &Run) -> bool {
        run.role != RunRole::Worker || self.is_follow_up(&run.id)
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
        decided.unwrap_or_else(|| ApprovalDecision {
            allow: false,
            message: Some(NOBODY.to_owned()),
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
