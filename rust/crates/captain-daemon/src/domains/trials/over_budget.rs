//! A leader's trial that costs more than agents may spend alone: the person decides (§21.4).
//!
//! A yes was struck off before the trial was made, which takes a checkout for each variant: when
//! Quoll stopped in those seconds, there was no trial and the leader heard nothing. And a leader that
//! asked again, as one may after a restart, got a second card like the first (exploratory, 12/30).

use std::sync::Arc;

use captain_adapters::Origin;
use captain_core::{Ask, AskKind, AskState, CreateAskParams};
use captain_protocol::CaptainError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Trials;
use super::budget::Resolved;
use super::start::is_yes;
use crate::domain::Call;
use crate::run_control::short_id;

/// Kept on disk until what the person answered is done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub task_id: String,
    pub resolved: Resolved,
    pub actor: String,
    pub leader_run: String,
}

impl Trials {
    /// The card for the same trial that waits for the person, or whose yes is being acted on.
    fn asked_before(&self, task_id: &str, r: &Resolved) -> Option<Ask> {
        let all = self.pending.all();
        let mut same = all
            .iter()
            .filter(|(_, p)| p.task_id == task_id && p.resolved == *r);
        same.find_map(|(id, _)| {
            let ask = self.store.query(|c| c.ask_get(id)).ok()?.ask;
            let yes = ask.answer.as_deref().is_some_and(is_yes);
            (ask.state == AskState::Open || yes).then_some(ask)
        })
    }

    pub(super) fn ask_for_budget(
        &self,
        task_id: &str,
        r: &Resolved,
        call: &Call,
        cap: f64,
    ) -> Result<Value, CaptainError> {
        let run = call.caller.run.as_ref();
        let leader_run = run.map(|run| run.id.clone()).unwrap_or_default();
        let pending = Pending {
            task_id: task_id.to_owned(),
            resolved: r.clone(),
            actor: call.caller.actor.clone(),
            leader_run: leader_run.clone(),
        };
        if let Some(ask) = self.asked_before(task_id, r) {
            // Whoever asked last hears the answer.
            self.pending.update(|m| {
                if let Some(p) = m.get_mut(&ask.id) {
                    *p = pending;
                }
            });
            return Ok(serde_json::to_value(ask).unwrap_or(Value::Null));
        }
        let variants: Vec<String> = r
            .variants
            .iter()
            .map(|v| match &v.effort {
                Some(e) => format!("{}:{e}", v.model),
                None => v.model.clone(),
            })
            .collect();
        let body = format!(
            "A leader wants to run a trial on task {} with {} (verifier {}) and a budget of ${:.2}, over the ${cap:.2} agents may start alone. Answer \"yes\" to start it; anything else declines.",
            short_id(task_id),
            variants.join(", "),
            r.verifier,
            r.budget_usd
        );
        let p = CreateAskParams {
            goes_on_with: None,
            reason: None,
            options: Vec::new(),
            body,
            task_id: Some(task_id.to_owned()),
            run_id: (!leader_run.is_empty()).then_some(leader_run),
            kind: Some(AskKind::Question),
            route_to: Some("user".into()),
            request_id: None,
        };
        let ask = self
            .store
            .command(call, |c, ctx| c.ask_create(ctx, &p))?
            .ask;
        self.pending.set(&ask.id, pending);
        Ok(serde_json::to_value(ask).unwrap_or(Value::Null))
    }

    /// What the person answered and the last daemon did not get to.
    pub(super) fn act_on_old_answers(self: &Arc<Self>) {
        let mut answered = Vec::new();
        for id in self.pending.all().into_keys() {
            let ask = self.store.query(|c| c.ask_get(&id)).ok().map(|got| got.ask);
            match ask {
                Some(a) if a.state == AskState::Open => {}
                Some(a) if a.closed_by.as_deref() == Some("user") => answered.push(id),
                // Withdrawn, or gone with its task.
                _ => self.pending.forget(&id),
            }
        }
        self.act_on_answers(answered);
    }

    pub(super) fn act_on_answers(self: &Arc<Self>, ids: Vec<String>) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            for id in ids {
                me.act_on(&id).await;
                // A stopping daemon is refused git, its store and agents: the next one does it.
                if me.rt.shutdown.is_cancelled() {
                    return;
                }
                me.pending.forget(&id);
            }
        });
    }

    async fn act_on(self: &Arc<Self>, ask_id: &str) {
        let Ok(ask) = self.store.query(|c| c.ask_get(ask_id)).map(|got| got.ask) else {
            return;
        };
        let Some(p) = self.pending.get(ask_id) else {
            return;
        };
        let answer = ask.answer.as_deref().unwrap_or_default();
        let task = short_id(&p.task_id);
        let note = if is_yes(answer) {
            let made = match self.made_since(&p, ask.answered_at.as_deref()) {
                Some(id) => Ok(id),
                None => self
                    .launch(&p.task_id, &p.resolved, &p.actor)
                    .await
                    .map(|t| t["id"].as_str().unwrap_or("it").to_owned()),
            };
            match made {
                Ok(id) => {
                    format!("[capi] The person approved your trial on task {task}: {id} started.")
                }
                Err(_) if self.rt.shutdown.is_cancelled() => return,
                Err(e) => format!(
                    "[capi] The person approved your trial on task {task}, but it could not start: {e}"
                ),
            }
        } else {
            format!("[capi] The person declined your trial on task {task} ({answer}).")
        };
        // Another one may have asked for the same meanwhile, and after a restart the leader goes on
        // as another run.
        let leader = self
            .pending
            .get(ask_id)
            .map_or(p.leader_run, |p| p.leader_run);
        let on = self.store.query(|c| c.run_carrying_on(&leader));
        let leader = on.ok().flatten().map_or(leader, |r| r.id);
        if leader.is_empty() {
            return;
        }
        let control = self.rt.run_control();
        if let Err(e) = control.send_to_run(&leader, &note, Origin::System).await {
            tracing::warn!(error = %e, "could not tell the leader about its trial");
        }
    }

    /// The trial this yes has made already, by a daemon that stopped right after.
    fn made_since(&self, p: &Pending, answered: Option<&str>) -> Option<String> {
        let trials = self.store.query(|c| c.trials_of_task(&p.task_id)).ok()?;
        let made = trials
            .into_iter()
            .map(|t| t.trial)
            .find(|t| t.created_by == p.actor && answered.is_some_and(|at| *t.created_at >= *at));
        made.map(|t| t.id)
    }
}
