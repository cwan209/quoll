//! A run the person typed into comes back to Quoll by itself. While it is theirs, what agents and
//! the daemon have for it waits (`held_for_takeover`), and only leaving the terminal in the app gave
//! it back: a worker whose terminal stayed open overnight never heard what its check had said, and
//! sat idle for 13 hours with no card (Luke 12/29).

use std::sync::Arc;
use std::time::Duration;

use captain_adapters::Origin;
use captain_core::{AgentStatus, Run, RunState, UpdateRunParams};

use super::{NOT_DELIVERED, NeedsUser, Runs, lock};

/// Without a key for this long, and with the agent's turn over, the person is done with it.
const QUIET_S: f64 = 60.0;
/// Times that, for a run that is not at an empty prompt: they may come back to what is open there.
const OPEN: u32 = 5;
/// Times that, whatever the run does. A turn that hangs is nobody's otherwise.
const LONG: u32 = 30;
/// When Quoll writes to the agent, mostly because the person just told it to: they are in its chat
/// and not in the terminal.
const FOR_QUOLL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Prompt,
    /// Words not sent yet. What Quoll sends goes beside them, not into the box.
    Draft,
    /// A menu or a dialog, or no telling.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    Keep,
    /// Theirs still, but what waits for it is worth a card.
    Tell,
    GiveBack,
}

/// Its turn is over. After an Esc no hook says so and the run stays `working`: then the agent's own
/// word counts.
fn rests(run: &Run) -> bool {
    match run.state {
        RunState::Idle | RunState::Stuck => true,
        RunState::Working => matches!(
            run.agent_status,
            Some(AgentStatus::Idle | AgentStatus::Done | AgentStatus::Error)
        ),
        _ => false,
    }
}

fn then(untouched: Duration, quiet: Duration, resting: bool, shows: Shows) -> Then {
    if untouched >= quiet * LONG
        || (resting && shows == Shows::Prompt && untouched >= quiet)
        || (resting && shows == Shows::Draft && untouched >= quiet * OPEN)
    {
        Then::GiveBack
    } else if resting && shows == Shows::Other && untouched >= quiet * OPEN {
        Then::Tell
    } else {
        Then::Keep
    }
}

impl Runs {
    /// Looks at the taken-over runs now and then, for as long as the daemon runs.
    pub fn watch_taken_over(self: &Arc<Self>) {
        let quiet = self.rt.config.seconds("CAPTAIN_HAND_BACK_SECONDS", QUIET_S);
        let quiet = Duration::from_secs_f64(quiet);
        let (me, stop) = (Arc::downgrade(self), self.rt.shutdown.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(quiet / 6) => {}
                }
                let Some(me) = me.upgrade() else { return };
                me.look_at_taken_over(quiet);
            }
        });
    }

    fn look_at_taken_over(&self, quiet: Duration) {
        let runs = self
            .store
            .query(captain_core::Core::runs_active)
            .unwrap_or_default();
        for run in runs.into_iter().map(|r| r.run).filter(|r| r.taken_over) {
            // Its process was started again since: nobody has the new one's terminal.
            let Some(untouched) = self.sup.untouched(&run.id) else {
                self.give_back(&run.id, Duration::ZERO);
                continue;
            };
            // They read what it answered before they go on.
            let untouched = self
                .since_last_turn(&run)
                .map_or(untouched, |t| t.min(untouched));
            match then(untouched, quiet, rests(&run), self.shows(&run)) {
                Then::Keep => {}
                Then::Tell => self.tell_what_waits(&run),
                Then::GiveBack => self.give_back(&run.id, quiet),
            }
        }
    }

    fn since_last_turn(&self, run: &Run) -> Option<Duration> {
        let at = crate::clock::ms_from_iso(run.last_signal_at.as_deref()?)?;
        let ms = u64::try_from(self.rt.clock.now_ms() - at).unwrap_or(0);
        Some(Duration::from_millis(ms))
    }

    fn shows(&self, run: &Run) -> Shows {
        let (Some(screen), Ok(adapter)) = (self.sup.probe(&run.id), self.adapter(&run.adapter))
        else {
            return Shows::Other;
        };
        if adapter.is_at_input_prompt(&screen) {
            Shows::Prompt
        } else if adapter.draft_aside_keys(&screen).is_some() {
            Shows::Draft
        } else {
            Shows::Other
        }
    }

    /// The run is Quoll's again, and what waited for it goes; unless the person typed within
    /// `quiet`, since the look that found them gone.
    pub(super) fn give_back(&self, run_id: &str, quiet: Duration) {
        // The row first: a key right after the other counts as taking it over again.
        self.set_theirs(run_id, false);
        if !self.sup.lend(run_id, quiet) {
            self.set_theirs(run_id, true);
            return;
        }
        tracing::info!(run_id, "a taken-over run goes back to Quoll");
        self.waits_no_more(run_id);
        self.spawn_flush(run_id);
    }

    /// It was handed back: the card about what waited for that goes.
    pub(super) fn waits_no_more(&self, run_id: &str) {
        let card = lock(&self.st).waits_told.remove(run_id);
        if let Some(card) = card {
            self.close_waiting_card(run_id, &card);
        }
    }

    /// The person typed on in a terminal that had gone back (`Supervisor::lend`).
    pub(super) fn taken_again(&self, run_id: &str) {
        self.set_theirs(run_id, true);
    }

    fn set_theirs(&self, run_id: &str, on: bool) {
        let p = UpdateRunParams {
            id: run_id.to_owned(),
            taken_over: Some(on),
            ..UpdateRunParams::default()
        };
        if let Err(e) = self.update(&p, "system") {
            tracing::warn!(run_id, error = %e, "could not note whose the run is");
        }
    }

    /// Quoll writes to a run the person left a moment ago: it need not wait for the quiet.
    pub fn give_back_for_quoll(&self, run_id: &str) {
        let Ok(run) = self.get(run_id) else { return };
        let left = self.sup.untouched(&run.id).is_none_or(|t| t >= FOR_QUOLL);
        if run.taken_over && rests(&run) && left && self.shows(&run) != Shows::Other {
            self.give_back(&run.id, FOR_QUOLL);
        }
    }

    fn tell_what_waits(&self, run: &Run) {
        let first = {
            let st = lock(&self.st);
            if st.waits_told.contains_key(&run.id) {
                return;
            }
            let held = |q: &&super::Queued| q.origin != Origin::User;
            let q = st.queued.get(&run.id).and_then(|q| q.iter().find(held));
            q.map(|q| q.text.clone())
        };
        let Some(text) = first else { return };
        let short = super::drafts::excerpt(&text);
        let body = format!(
            "{NOT_DELIVERED} yet (the agent's terminal has a question, a menu or unsent text open; the message goes by itself once that is closed): {short}"
        );
        lock(&self.st)
            .waits_told
            .insert(run.id.clone(), body.clone());
        self.needs_user(run, NeedsUser::MessageNotDelivered, body, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_back_when_the_person_is_done_and_not_before() {
        let quiet = Duration::from_secs(60);
        let at = |s, resting, shows| then(Duration::from_secs(s), quiet, resting, shows);
        assert_eq!(at(59, true, Shows::Prompt), Then::Keep);
        assert_eq!(at(60, true, Shows::Prompt), Then::GiveBack);
        // Half a sentence in the box, or a turn that goes on.
        assert_eq!(at(299, true, Shows::Draft), Then::Keep);
        assert_eq!(at(300, true, Shows::Draft), Then::GiveBack);
        assert_eq!(at(1799, false, Shows::Prompt), Then::Keep);
        // A menu keeps it, but not in silence, and not for good.
        assert_eq!(at(299, true, Shows::Other), Then::Keep);
        assert_eq!(at(300, true, Shows::Other), Then::Tell);
        for resting in [true, false] {
            assert_eq!(at(1800, resting, Shows::Other), Then::GiveBack);
        }
    }
}
