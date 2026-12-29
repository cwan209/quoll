//! Work that could not go out because the network was away (a VPN that is off, a laptop that just
//! woke up) is not the person's to solve: Captain tries again by itself, and says so on a card when
//! that has not helped for about half an hour. It goes on trying behind the card, which closes once
//! the work is out: a network that came back needed the person's click (Luke, 12/24). Without gh
//! or git signed in (`locked_out.rs`) the card comes at once, but one for all tasks, and they all go out after the sign-in:
//! each had its own card and wanted its own click (exploratory 12/26). Anything else, such as a
//! refused push, raises its card at once. A computer that is full (`no_room.rs`) is waited for as
//! the network is, and one card then speaks for every task.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use captain_core::domains::asks::DismissParams;
use captain_core::{Ask, AskListParams, AskState, Task};
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::locked_out::{LockedOut, NOTES};
use super::no_room::{ROOM_NOTE, held, is_no_room};
use super::sent_by_hand::is_card;
use super::unfinished::BROKE_OFF;
use crate::own_lock::{self, OwnGuard};

/// How long to wait before each new try. After the last one comes the card.
pub(crate) const PAUSES: [Duration; 7] = [
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(10 * 60),
];
/// Between two tries once the card is there.
pub(super) const BEHIND_THE_CARD: Duration = Duration::from_secs(5 * 60);
/// The same for the task whose card asks to sign in: the others follow it at once.
const SIGN_IN: Duration = Duration::from_secs(60);
/// For the others where git is not let in: many servers shut out who fails five times in ten
/// minutes.
const GIT_BEHIND: Duration = Duration::from_secs(30 * 60);

/// How git, ssh and gh say that they did not get through to the other side, or that it is down or
/// wants to be left alone for a while, in lower case.
const OFFLINE: [&str; 35] = [
    "could not resolve host",
    "could not resolve proxy",
    "temporary failure in name resolution",
    "no such host",
    "failed to connect to",
    "couldn't connect to server",
    "error connecting to",
    "connection refused",
    "connection reset",
    "connection timed out",
    "operation timed out",
    "i/o timeout",
    "tls handshake timeout",
    "network is unreachable",
    "network is down",
    "no route to host",
    "timed out after",
    "http 500",
    "http 502",
    "http 503",
    "http 504",
    "returned error: 50",
    "rate limit exceeded",
    "secondary rate limit",
    // Cut off on the way, by a bad line or a firewall: git over https, ssh, gh.
    "ssl_error_syscall",
    "unexpected eof while reading",
    "empty reply from server",
    "early eof",
    "curl 56",
    "curl 92",
    "connection closed by",
    "closed by remote host",
    "send disconnect: broken pipe",
    "\": eof",
    "\": unexpected eof",
];

/// Words of an answer from the other side: it was reached, so trying again changes nothing.
const ANSWERED: [&str; 5] = [
    "[rejected]",
    "[remote rejected]",
    "permission denied",
    "authentication failed",
    "returned error: 40",
];

pub(crate) fn is_offline(why: &str) -> bool {
    let why = why.to_lowercase();
    OFFLINE.iter().any(|w| why.contains(w)) && !ANSWERED.iter().any(|w| why.contains(w))
}

/// Starts the note on a finished task that could not be delivered for now.
const AWAY_NOTE: &str = "GitHub did not answer, or the network was away: ";

/// Whether a history entry says that a task is delivered later, by itself.
pub(crate) fn waits_for_network(note: &str) -> bool {
    let note = note.strip_prefix("note: ");
    note.is_some_and(|n| {
        // The last is what a card says that Quoll goes on trying behind.
        n.starts_with(AWAY_NOTE)
            || n.starts_with(ROOM_NOTE)
            || NOTES.iter().any(|w| n.starts_with(w))
            || n.ends_with(KEEPS_TRYING)
    })
}

/// The last line of such a card. The desktop app reads it (`views/asks/quiet.rs`).
const KEEPS_TRYING: &str =
    "Quoll keeps trying by itself, and this card closes once the work is out.";

/// The card says that the network was away, and nothing else is in the way.
pub(super) fn is_offline_card(ask: &Ask) -> bool {
    gives_reason(ask, is_offline)
}

pub(super) fn is_no_room_card(ask: &Ask) -> bool {
    gives_reason(ask, is_no_room)
}

fn is_sign_in_card(ask: &Ask) -> bool {
    gives_reason(ask, |why| LockedOut::of(why).is_some())
}

fn gives_reason(ask: &Ask, is: impl Fn(&str) -> bool) -> bool {
    let body = ask.text();
    is_card(ask)
        && [
            "Could not push ",
            ", but gh could not open a PR: ",
            BROKE_OFF,
        ]
        .iter()
        .filter_map(|w| body.split_once(w))
        .any(|(_, why)| is(why))
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// The number of the try to come; nobody is bothered yet.
    Quiet(usize),
    /// Time for the card, with more tries behind it.
    Card,
}

#[derive(Debug, Default)]
struct Wait {
    tries: usize,
    /// When to try again; `None` while a try runs.
    at: Option<Instant>,
    /// It waits for the person to sign in, not for the network.
    sign_in: bool,
    /// Why the last try failed (`undelivered.rs`).
    why: String,
}

/// Tasks whose delivery waits for the network. Only in memory: a new daemon tries at once, since
/// such a task stays in `landing-in-flight.json`.
#[derive(Debug, Default)]
pub(super) struct Waits {
    tasks: Mutex<HashMap<String, Wait>>,
    /// A card for all tasks is being written: two tasks that fail together must not both find
    /// that there is none yet.
    asking: AtomicBool,
}

impl Waits {
    fn lock(&self) -> OwnGuard<'_, HashMap<String, Wait>> {
        own_lock::lock(&self.tasks)
    }

    pub(super) fn begin(&self, task: &str) {
        if let Some(w) = self.lock().get_mut(task) {
            w.at = None;
        }
    }

    /// The person asked for this try, so they hear how it went.
    pub(super) fn begin_last(&self, task: &str) {
        let mut all = self.lock();
        let w = all.entry(task.to_owned()).or_default();
        w.tries = PAUSES.len();
        w.at = None;
    }

    /// The tasks that wait for the person, or for longer than is kept from them, and why.
    pub(super) fn past_quiet(&self) -> Vec<(String, String)> {
        let all = self.lock();
        let told = all
            .iter()
            .filter(|(_, w)| w.sign_in || w.tries >= PAUSES.len());
        told.map(|(id, w)| (id.clone(), w.why.clone())).collect()
    }

    fn failed(&self, task: &str, why: &str) {
        if let Some(w) = self.lock().get_mut(task) {
            why.clone_into(&mut w.why);
        }
    }

    fn plan(&self, task: &str, now: Instant) -> Next {
        let mut all = self.lock();
        let w = all.entry(task.to_owned()).or_default();
        w.sign_in = false;
        let Some(pause) = PAUSES.get(w.tries) else {
            w.at = Some(now + BEHIND_THE_CARD);
            return Next::Card;
        };
        w.at = Some(now + *pause);
        w.tries += 1;
        Next::Quiet(w.tries)
    }

    fn plan_sign_in(&self, task: &str, at: Instant) {
        let mut all = self.lock();
        let w = all.entry(task.to_owned()).or_default();
        w.at = Some(at);
        w.sign_in = true;
    }

    /// It waits for other work, not for the network. Whether it did not wait yet.
    pub(super) fn plan_after(&self, task: &str, at: Instant) -> bool {
        let mut all = self.lock();
        let first = !all.contains_key(task);
        let w = all.entry(task.to_owned()).or_default();
        w.at = Some(at);
        w.sign_in = false;
        first
    }

    pub(super) fn is_for_sign_in(&self, task: &str) -> bool {
        self.lock().get(task).is_some_and(|w| w.sign_in)
    }

    /// One of them went out, so the person has signed in: the others need not wait any longer.
    pub(super) fn signed_in(&self, now: Instant) {
        for w in self.lock().values_mut().filter(|w| w.sign_in) {
            w.at = w.at.map(|_| now);
        }
    }

    /// The person had it sent themselves (`task.openPr`): its own next try, which finds the PR and
    /// ends the wait, comes at once, and so do those of the others that wait for the same sign-in.
    pub(super) fn sent_by_hand(&self, task: &str, now: Instant) {
        let sign_in = {
            let mut all = self.lock();
            let Some(w) = all.get_mut(task) else {
                return;
            };
            w.at = w.at.map(|_| now);
            w.sign_in
        };
        if sign_in {
            self.signed_in(now);
        }
    }

    fn stop(&self, task: &str) {
        self.lock().remove(task);
    }

    /// Whether another try is planned; if not, the task's count is over.
    pub(super) fn is_waiting(&self, task: &str) -> bool {
        let mut all = self.lock();
        let waiting = all.get(task).is_some_and(|w| w.at.is_some());
        if !waiting {
            all.remove(task);
        }
        waiting
    }

    fn take_due(&self, now: Instant, in_flight: &HashSet<String>) -> Vec<String> {
        let mut all = self.lock();
        let due = all
            .iter_mut()
            // The try that planned this one is not through yet: taken now, it would be turned away
            // and forgotten.
            .filter(|(id, w)| w.at.is_some_and(|t| t <= now) && !in_flight.contains(*id));
        due.map(|(id, w)| {
            w.at = None;
            id.clone()
        })
        .collect()
    }
}

impl ShipTrees {
    /// A push or a PR that failed: later again when only the network was away, else a card.
    pub(super) fn not_sent(&self, task: &Task, why: &str) -> Result<(), CaptainError> {
        if let Some(by) = LockedOut::of(why) {
            return self.signed_out(task, why, &by);
        }
        let no_room = is_no_room(why);
        if !no_room && !is_offline(why) {
            return self.ask(task, why);
        }
        if no_room {
            self.rt
                .count_files("a finished task could not be delivered");
        }
        let next = self.waits.plan(&task.id, Instant::now());
        self.waits.failed(&task.id, why);
        match next {
            Next::Quiet(n) => {
                tracing::info!(
                    task = task.id,
                    tries = n,
                    why,
                    "no network or no room to deliver a task"
                );
                if n == 1 {
                    let note = if no_room { ROOM_NOTE } else { AWAY_NOTE };
                    self.note(
                        &task.id,
                        format!("{note}Quoll tries again by itself. {why}"),
                    )?;
                }
                Ok(())
            }
            // Put away with its card; out of the archive it is delivered again (`restored.rs`).
            Next::Card if task.archived_at.is_some() => {
                self.waits.stop(&task.id);
                Ok(())
            }
            Next::Card if no_room => self.no_room_card(task, why),
            // One card for one outage, also when git words the next failure differently.
            Next::Card if self.knows_of_outage(task)? => Ok(()),
            Next::Card => self.ask(task, &format!("{why}\n{KEEPS_TRYING}")),
        }
    }

    /// The whole computer is full, whichever task met it.
    fn no_room_card(&self, task: &Task, why: &str) -> Result<(), CaptainError> {
        // Another task's card is being written; this one looks again at its next try.
        if self.waits.asking.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let done = self.cards_where(is_no_room_card).and_then(|cards| {
            if self.knows(task, &cards)? {
                return Ok(());
            }
            let most = held(why, self.rt.most_files());
            self.ask(task, &format!("{why}\n{most}{KEEPS_TRYING}"))
        });
        self.waits.asking.store(false, Ordering::SeqCst);
        done
    }

    pub(super) fn cards_where(&self, is: impl Fn(&Ask) -> bool) -> Result<Vec<Ask>, CaptainError> {
        let mut asks = self.store.query(|c| c.ask_all(&AskListParams::default()))?;
        asks.retain(is);
        Ok(asks)
    }

    /// One sign-in helps every task, so one card asks for it.
    fn signed_out(&self, task: &Task, why: &str, by: &LockedOut) -> Result<(), CaptainError> {
        if task.archived_at.is_some() {
            self.waits.stop(&task.id);
            return Ok(());
        }
        let first = !self.waits.is_for_sign_in(&task.id);
        let own = if self.waits.asking.swap(true, Ordering::SeqCst) {
            false
        } else {
            let own = self.sign_in_card(task, why, by);
            self.waits.asking.store(false, Ordering::SeqCst);
            own?
        };
        let pause = match (by, own) {
            (LockedOut::Gh, true) => SIGN_IN,
            (LockedOut::Gh, false) | (_, true) => BEHIND_THE_CARD,
            (_, false) => GIT_BEHIND,
        };
        self.waits.plan_sign_in(&task.id, Instant::now() + pause);
        self.waits.failed(&task.id, why);
        if first && !own {
            self.note(
                &task.id,
                format!(
                    "{}Quoll delivers it by itself once it can. {why}",
                    by.note()
                ),
            )?;
        }
        Ok(())
    }

    /// The cards, open or not, that ask for what `task` waits for.
    pub(super) fn sign_in_cards(
        &self,
        task: &Task,
        by: &LockedOut,
    ) -> Result<Vec<Ask>, CaptainError> {
        let repo =
            |task: &str| Ok::<_, CaptainError>(self.worktrees.record_of(task)?.map(|r| r.repo));
        let here = repo(&task.id)?;
        let mut cards =
            self.cards_where(|a| gives_reason(a, |why| LockedOut::of(why).as_ref() == Some(by)))?;
        if by.is_of_one_repo() {
            // Another repository's card says nothing about this one.
            let mut same = Vec::new();
            for a in cards {
                if repo(a.task_id.as_deref().unwrap_or_default())? == here {
                    same.push(a);
                }
            }
            cards = same;
        }
        Ok(cards)
    }

    /// Asks for the sign-in unless the person knows. Whether the open card is this task's.
    fn sign_in_card(&self, task: &Task, why: &str, by: &LockedOut) -> Result<bool, CaptainError> {
        let cards = self.sign_in_cards(task, by)?;
        if !self.knows(task, &cards)? {
            self.ask(task, &format!("{why}\n{KEEPS_TRYING}"))?;
            return Ok(true);
        }
        let own = |a: &Ask| a.state == AskState::Open && a.task_id.as_ref() == Some(&task.id);
        Ok(cards.iter().any(own))
    }

    fn knows_of_outage(&self, task: &Task) -> Result<bool, CaptainError> {
        let mut asks = self.asks_of(task)?;
        asks.retain(is_offline_card);
        self.knows(task, &asks)
    }

    /// The person has one of these cards, or closed it since the task was done. After "Try again"
    /// they do not know how that went.
    fn knows(&self, task: &Task, cards: &[Ask]) -> Result<bool, CaptainError> {
        let since = self.done_since(task)?;
        Ok(cards.iter().any(|a| match a.state {
            AskState::Open => true,
            AskState::Dismissed => a.closed_by.as_deref() == Some("user") && a.created_at >= since,
            AskState::Answered => false,
        }))
    }

    /// Nothing waits for the network or a sign-in any more: the work is out, or another card says
    /// what is in the way now.
    pub(super) fn close_offline_cards(&self, task: &Task) -> Result<(), CaptainError> {
        for ask in self.asks_of(task)? {
            let why = if is_offline_card(&ask) {
                "the network is back"
            } else if is_no_room_card(&ask) {
                "the computer has room again"
            } else if is_sign_in_card(&ask) {
                "signed in again"
            } else {
                continue;
            };
            if ask.state != AskState::Open {
                continue;
            }
            let p = DismissParams {
                id: ask.id,
                reason: Some(why.into()),
            };
            self.store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        }
        Ok(())
    }

    /// Tries again whatever has waited long enough at `now`.
    pub(super) fn send_waiting(self: &Arc<Self>, now: Instant) {
        let in_flight = self
            .in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for id in self.waits.take_due(now, &in_flight) {
            let me = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(e) = me.ship(&id).await {
                    tracing::error!(task = id, error = %e, "shipping a finished tree again failed");
                }
                if !me.waits.is_waiting(&id) {
                    me.look_how_it_lands(&id).await;
                }
                // Reopened meanwhile: nothing to deliver any more.
                if !me.waits.is_waiting(&id) && matches!(me.due(&id), Ok(None)) {
                    me.saved.forget(&id);
                }
            });
        }
    }
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
