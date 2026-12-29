//! The account's usage limit (exploratory D11, 12/22). Every agent ran into it for itself, each
//! with a card, again after every restart, and nothing went on once it was over.
//!
//! The adapter says that a turn ended at the limit (`ErrorKind::RateLimit`), and when it resets if
//! the agent knows. From then on there is one card and no new agent starts. At the reset, or after
//! growing pauses when it is not known, one of the agents that stopped is told to go on; when that
//! works, so are the others. Kept on disk: a daemon that starts meanwhile resumes the agents
//! without a word and waits on.
//!
//! Each program has an account of its own, so what one of them ran into says nothing of the others:
//! Codex at its limit has Codex's agents wait, with a card of its own (exploratory test, 12/29).

use captain_protocol::AskReason;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use captain_adapters::{Origin, pick};
use captain_core::domains::asks::DismissParams;
use captain_core::{
    Ask, AskKind, AskListParams, AskState, CreateAskParams, Run, RunRole, RunState,
};
use serde::{Deserialize, Serialize};

use super::{Runs, lock, signed_out};
use crate::files::{keep, keep_json};
use crate::run_control::StoppedBy;

/// How the card starts: how the daemon finds it again, and what the desktop app reads.
const LEAD: &str = "The usage limit is reached";
/// The same for another program than Claude, after its name.
const USED_UP: &str = " has used up its limit";
const GO_ON: &str = "Your last turn ended because the usage limit was reached. It is over now: continue with your task from where you stopped.";
const FIRST_MS: i64 = 5 * 60_000;
const LONGEST_MS: i64 = 60 * 60_000;
/// After the reset time: clocks differ.
const MARGIN_MS: i64 = 30_000;
const MAX_SAID: usize = 300;
const STARTING_POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limit {
    /// When to try next (ms).
    until: i64,
    /// Tries that ran into it, the first included.
    times: u32,
    /// Runs to tell to go on, the next one to try first.
    waiting: Vec<String>,
    /// The run being tried.
    #[serde(default)]
    tried: Option<String>,
    /// Not the usage limit: the program does not accept the sign-in or the account (`signed_out.rs`).
    #[serde(default)]
    sign_in: bool,
}

impl Limit {
    const fn stopped_by(&self) -> StoppedBy {
        if self.sign_in {
            StoppedBy::SignIn
        } else {
            StoppedBy::Limit
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct LimitState {
    limit: Option<Limit>,
    /// When the agent says that the limit it has used up resets (ms).
    resets_at: Option<i64>,
}

/// By the program whose account it is.
#[derive(Debug, Default)]
pub(super) struct Limits(BTreeMap<String, LimitState>);

impl Limits {
    fn of(&mut self, program: &str) -> &mut LimitState {
        self.0.entry(program.to_owned()).or_default()
    }

    fn known(&self, program: &str) -> Option<&Limit> {
        self.0.get(program)?.limit.as_ref()
    }
}

/// Whom to try now.
#[derive(Debug, PartialEq, Eq)]
enum Due {
    NotYet,
    Nobody,
    Try(String),
}

impl LimitState {
    fn next_try(&self, times: u32, first: i64, now: i64) -> i64 {
        // Nobody says when the person signs in, and a try costs nothing.
        if self.is_sign_in() {
            return now + first;
        }
        let grown = first.saturating_mul(1_i64 << times.saturating_sub(1).min(10));
        self.resets_at
            .filter(|t| *t > now)
            .map_or(now + grown.min(LONGEST_MS), |t| t + MARGIN_MS)
    }

    fn is_sign_in(&self) -> bool {
        self.limit.as_ref().is_some_and(|l| l.sign_in)
    }

    /// A run ended its turn at the limit. True when that is news.
    fn hit(&mut self, run: Option<&str>, sign_in: bool, first: i64, now: i64) -> bool {
        let known = self.limit.is_some();
        let l = self.limit.get_or_insert_default();
        if !known || (run.is_some() && l.tried.as_deref() == run) {
            l.times += 1;
            l.tried = None;
            l.sign_in = sign_in;
            let times = l.times;
            let until = self.next_try(times, first, now);
            self.limit.get_or_insert_default().until = until;
        }
        let l = self.limit.get_or_insert_default();
        if let Some(r) = run.filter(|r| !l.waiting.iter().any(|w| w == r)) {
            l.waiting.push(r.to_owned());
        }
        !known
    }

    /// The run to try now, if it is time; the others get their turn at the next try.
    fn due(&mut self, first: i64, now: i64) -> Due {
        let Some(times) = self
            .limit
            .as_ref()
            .filter(|l| l.until <= now)
            .map(|l| l.times)
        else {
            return Due::NotYet;
        };
        let until = self.next_try(times, first, now);
        let Some(l) = self.limit.as_mut().filter(|l| !l.waiting.is_empty()) else {
            return Due::Nobody;
        };
        l.waiting.rotate_left(1);
        l.tried = l.waiting.last().cloned();
        l.until = until;
        l.tried.clone().map_or(Due::Nobody, Due::Try)
    }
}

/// How the card about `program` starts.
fn lead(program: &str, sign_in: bool) -> String {
    match (pick::called(program), sign_in) {
        ("Claude", true) => signed_out::LEAD.into(),
        ("Claude", false) => LEAD.into(),
        (name, true) => format!("{name}{}", signed_out::REFUSED),
        (name, false) => format!("{name}{USED_UP}"),
    }
}

fn is_card(a: &Ask, program: &str, sign_in: bool) -> bool {
    let lead = lead(program, sign_in);
    a.text().starts_with(&lead)
        && if sign_in {
            a.is_for(AskReason::FailedTurn) && a.run_id.is_none()
        } else {
            a.is_card(AskReason::UsageLimit, &lead)
        }
}

impl Runs {
    /// Whether the program that most agents use is at its limit: no new agent starts.
    #[must_use]
    pub fn is_limited(&self) -> bool {
        self.is_limited_as(pick::agent_of(&self.rt.config.default_model))
    }

    pub(super) fn is_limited_as(&self, program: &str) -> bool {
        lock(&self.limit).known(program).is_some()
    }

    fn first_pause(&self) -> i64 {
        self.rt
            .config
            .test_ms("CAPTAIN_TEST_LIMIT_MS")
            .and_then(|ms| i64::try_from(ms).ok())
            .unwrap_or(FIRST_MS)
    }

    fn limit_file(&self, program: &str) -> PathBuf {
        self.opts.home.join(match program {
            "claude-code" => "usage-limit.json".into(),
            other => format!("usage-limit-{other}.json"),
        })
    }

    fn save_limit(&self, program: &str) {
        let limit = lock(&self.limit).known(program).cloned();
        let path = self.limit_file(program);
        let done = match limit {
            Some(l) => keep_json(&path, &l, true),
            None => keep(&path, None, true),
        };
        if let Err(e) = done {
            tracing::warn!(error = %e, "could not save the usage limit");
        }
    }

    pub(super) fn on_limit(&self, run: &Run, said: &str, sign_in: bool) {
        let goes_on =
            run.role == RunRole::Captain || (run.task_id.is_some() && !self.is_follow_up(&run.id));
        let program = run.adapter.as_str();
        let news = lock(&self.limit).of(program).hit(
            goes_on.then_some(run.id.as_str()),
            sign_in,
            self.first_pause(),
            self.rt.clock.now_ms(),
        );
        self.save_limit(program);
        if news {
            tracing::warn!(
                run_id = run.id,
                said,
                sign_in,
                program,
                "usage limit reached or signed out: its agents wait"
            );
            self.wait_for_limit(program);
        }
        // As it stands now: the one that was tried may have met the other of the two.
        let sign_in = lock(&self.limit).of(program).is_sign_in();
        let (ours, other): (Vec<Ask>, Vec<Ask>) =
            (self.limit_cards(program).into_iter()).partition(|a| is_card(a, program, sign_in));
        for a in other {
            self.dismiss(&a.id, "something else is in the way now");
        }
        if ours.is_empty() {
            let lead = lead(program, sign_in);
            let reason = if sign_in {
                AskReason::FailedTurn
            } else {
                AskReason::UsageLimit
            };
            let next = if program == pick::agent_of(&self.rt.config.default_model) {
                "Quoll starts no new agent. It tries again by itself, and once that works every agent goes on from where it stopped.".to_owned()
            } else {
                format!(
                    "Quoll tries again by itself, and once that works every {} agent goes on from where it stopped.",
                    pick::called(program)
                )
            };
            let said: String = said.trim().chars().take(MAX_SAID).collect();
            let p = CreateAskParams {
                body: format!(
                    "{lead}. {next} Close this card to try right now.\nThe agent says: {said}"
                ),
                kind: Some(AskKind::Stuck),
                reason: Some(reason),
                route_to: Some("user".into()),
                ..CreateAskParams::default()
            };
            if let Err(e) = self
                .store
                .command_as("system", |c, ctx| c.ask_create(ctx, &p))
            {
                tracing::error!(error = %e, "could not tell about the usage limit");
            }
        }
    }

    pub(super) fn on_limit_reset_known(&self, program: &str, at: i64) {
        let mut all = lock(&self.limit);
        let st = all.of(program);
        if st.resets_at == Some(at) {
            return;
        }
        st.resets_at = Some(at);
        let now = self.rt.clock.now_ms();
        if let Some(l) = st
            .limit
            .as_mut()
            .filter(|l| l.tried.is_none() && !l.sign_in && at > now)
        {
            l.until = at + MARGIN_MS;
        }
        drop(all);
        self.save_limit(program);
    }

    /// A run got something done: over, if it was one the limit had stopped. Captain's own turn
    /// only says that it is worth a try now, unless it had stopped there itself: there are limits of
    /// a single model, and each word to a Captain on another one woke every agent into the same
    /// limit, with a new card (12/23).
    pub(super) fn limit_is_over_for(&self, run: &Run, turn_ended: bool) {
        let program = run.adapter.as_str();
        let mut all = lock(&self.limit);
        let Some(l) = all.of(program).limit.as_mut() else {
            return;
        };
        if l.waiting.contains(&run.id) {
            drop(all);
            self.lift_limit(program, Some(&run.id));
        } else if l.sign_in && turn_ended {
            // The sign-in is the same for all.
            drop(all);
            self.lift_limit(program, None);
        } else if run.role == RunRole::Captain && turn_ended && l.tried.is_none() {
            l.until = 0;
        }
    }

    fn lift_limit(&self, program: &str, went_on: Option<&str>) {
        let Some(l) = lock(&self.limit).of(program).limit.take() else {
            return;
        };
        self.save_limit(program);
        tracing::info!(
            program,
            waiting = l.waiting.len(),
            "the usage limit is over"
        );
        for a in self.limit_cards(program) {
            let p = DismissParams {
                id: a.id.clone(),
                reason: Some("the limit is over".into()),
            };
            if let Err(e) = self
                .store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))
            {
                tracing::warn!(ask = a.id, error = %e, "could not close the usage limit's card");
            }
        }
        let Some(me) = self.me() else { return };
        let went_on = went_on.map(str::to_owned);
        let by = l.stopped_by();
        tokio::spawn(async move {
            for id in l.waiting {
                if went_on.as_ref() != Some(&id) {
                    while me.is_starting(&id) && !me.rt.shutdown.is_cancelled() {
                        tokio::time::sleep(STARTING_POLL).await;
                    }
                    me.tell_to_go_on(&id, by).await;
                }
            }
        });
    }

    /// Resumed after a restart, and its session is not up yet: it cannot be told anything.
    fn is_starting(&self, id: &str) -> bool {
        self.get(id)
            .is_ok_and(|r| matches!(r.state, RunState::Queued | RunState::Starting))
    }

    /// False when the run is over, or carried on already.
    pub(super) async fn tell_to_go_on(&self, id: &str, by: StoppedBy) -> bool {
        let Some(run) = self
            .get(id)
            .ok()
            .filter(|r| matches!(r.state, RunState::Errored | RunState::Idle))
        else {
            return false;
        };
        if run.role == RunRole::Captain {
            return match self.captain.get() {
                Some(c) => c.go_on(id, by).await,
                None => false,
            };
        }
        let text = match by {
            StoppedBy::Limit => GO_ON,
            StoppedBy::SignIn => signed_out::GO_ON,
            StoppedBy::Outage => super::outage::GO_ON,
        };
        let text = text.replace("Claude", pick::called(&run.adapter));
        match self.send_to_run(id, &text, Origin::System).await {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!(run_id = id, error = %e, "could not tell a run to go on");
                false
            }
        }
    }

    fn limit_cards(&self, program: &str) -> Vec<Ask> {
        let open = self.store.query(|c| {
            c.ask_all(&AskListParams {
                state: Some(AskState::Open),
                route_to: Some("user".into()),
                ..AskListParams::default()
            })
        });
        let mut open = open.unwrap_or_default();
        open.retain(|a| is_card(a, program, true) || is_card(a, program, false));
        open
    }

    pub(super) fn wait_for_limit(&self, program: &str) {
        let Some(me) = self.me() else { return };
        let program = program.to_owned();
        // The clock, not one long sleep: that stands still while the computer sleeps.
        let every = Duration::from_millis(
            u64::try_from(self.first_pause() / 10)
                .unwrap_or(5000)
                .clamp(50, 5000),
        );
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if me.rt.shutdown.is_cancelled() || !me.is_limited_as(&program) {
                    return;
                }
                if me.limit_cards(&program).is_empty()
                    && let Some(l) =
                        (lock(&me.limit).of(&program).limit.as_mut()).filter(|l| l.tried.is_none())
                {
                    l.until = 0;
                }
                me.try_next(&program).await;
            }
        });
    }

    /// Has one of those who wait go on, if it is time. The next one at once where one is gone.
    async fn try_next(&self, program: &str) {
        loop {
            let due =
                (lock(&self.limit).of(program)).due(self.first_pause(), self.rt.clock.now_ms());
            match due {
                Due::NotYet => return,
                // Nobody to try it with: the next agent that starts will tell.
                Due::Nobody => return self.lift_limit(program, None),
                // Forgotten, it sat at its prompt for good, without a card (exploratory I102, 12/24).
                Due::Try(id) if self.is_starting(&id) => return self.try_soon(program),
                Due::Try(id) => {
                    self.save_limit(program);
                    let by = (lock(&self.limit).known(program))
                        .map_or(StoppedBy::Limit, Limit::stopped_by);
                    if self.tell_to_go_on(&id, by).await {
                        return;
                    }
                    self.forget_waiting(program, &id);
                }
            }
        }
    }

    pub fn waits_for_limit(&self, run_id: &str) -> bool {
        let all = lock(&self.limit);
        all.0
            .values()
            .filter_map(|st| st.limit.as_ref())
            .any(|l| l.waiting.iter().any(|w| w == run_id))
    }

    /// At the next look, starting with the next of those who wait.
    fn try_soon(&self, program: &str) {
        if let Some(l) = lock(&self.limit).of(program).limit.as_mut() {
            l.tried = None;
            l.until = 0;
        }
    }

    fn forget_waiting(&self, program: &str, id: &str) {
        if let Some(l) = lock(&self.limit).of(program).limit.as_mut() {
            l.waiting.retain(|w| w != id);
            l.tried = None;
            l.until = 0;
        }
    }

    /// What the last daemon knew of it: the programs that wait. Before its runs are resumed; after that,
    /// [`Runs::wait_for_limit`]: until then those who wait are the last daemon's runs, all over.
    pub(super) fn load_limit(&self) -> Vec<String> {
        let mut waits = Vec::new();
        for program in self.adapters.keys() {
            let kept = std::fs::read(self.limit_file(program)).ok();
            if let Some(l) = kept.and_then(|b| serde_json::from_slice::<Limit>(&b).ok()) {
                lock(&self.limit).of(program).limit = Some(Limit { tried: None, ..l });
                waits.push(program.clone());
            }
        }
        waits
    }

    /// `next` carries on for `run`, which waits for the limit or, unless it was `idle`, would run
    /// into it now.
    pub(super) fn limit_resumed(&self, run: &Run, next: &str, idle: bool) {
        if let Some(l) = lock(&self.limit).of(&run.adapter).limit.as_mut() {
            // In its place: those the limit stopped are tried before those the restart cut off.
            if let Some(w) = l.waiting.iter_mut().find(|w| **w == run.id) {
                next.clone_into(w);
            } else if !idle {
                l.waiting.push(next.to_owned());
            }
        }
        self.save_limit(&run.adapter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_tried_at_a_time_after_growing_pauses() {
        let mut s = LimitState::default();
        assert!(s.hit(Some("a"), false, 100, 1000));
        assert!(!s.hit(Some("b"), false, 100, 1010), "the same limit");
        assert_eq!(s.due(100, 1099), Due::NotYet);
        assert_eq!(s.due(100, 1100), Due::Try("a".into()));
        assert_eq!(s.due(100, 1101), Due::NotYet, "it is being tried");
        assert!(!s.hit(Some("a"), false, 100, 1110));
        assert_eq!(s.due(100, 1309), Due::NotYet);
        assert_eq!(s.due(100, 1310), Due::Try("b".into()));
    }

    #[test]
    fn the_reset_time_wins_when_it_is_known() {
        let mut s = LimitState {
            resets_at: Some(900_000),
            ..LimitState::default()
        };
        s.hit(Some("a"), false, 100, 1000);
        assert_eq!(s.due(100, 900_000), Due::NotYet);
        assert_eq!(s.due(100, 900_000 + MARGIN_MS), Due::Try("a".into()));
    }

    #[test]
    fn a_sign_in_is_tried_at_an_even_pace_and_can_turn_into_the_limit() {
        let mut s = LimitState {
            resets_at: Some(900_000),
            ..LimitState::default()
        };
        assert!(s.hit(Some("a"), true, 100, 1000));
        for at in [1100, 1200, 1300] {
            assert_eq!(s.due(100, at - 1), Due::NotYet);
            assert_eq!(s.due(100, at), Due::Try("a".into()));
            s.hit(Some("a"), true, 100, at);
        }
        // Another agent's error does not say what the one that is tried meets.
        s.hit(Some("b"), false, 100, 1310);
        assert!(s.is_sign_in());
        assert_eq!(s.due(100, 1400), Due::Try("a".into()));
        s.hit(Some("a"), false, 100, 1410);
        assert!(!s.is_sign_in());
        assert_eq!(s.due(100, 899_000), Due::NotYet);
    }

    #[test]
    fn each_program_has_a_limit_and_a_card_of_its_own() {
        let mut all = Limits::default();
        all.of("codex").hit(Some("a"), false, 100, 0);
        assert!(all.known("codex").is_some());
        assert!(all.known("claude-code").is_none());
        let leads = ["claude-code", "codex", "gemini"]
            .map(|p| [true, false].map(|sign_in| lead(p, sign_in)));
        for (i, one) in leads.iter().flatten().enumerate() {
            let same = leads
                .iter()
                .flatten()
                .filter(|o| o.starts_with(one.as_str()));
            assert_eq!(same.count(), 1, "{i}: {one}");
        }
    }

    #[test]
    fn nobody_waits_nothing_to_try() {
        let mut s = LimitState::default();
        s.hit(None, false, 100, 0);
        assert_eq!(s.due(100, 100), Due::Nobody);
    }
}
