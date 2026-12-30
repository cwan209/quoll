//! The answers on the card about a finished task's PR. "Reopen the task and say what to do, or
//! answer on the PR yourself" left the person to work out the next step ("I don't know what it wants
//! from me", Luke, 12/30): each answer does the thing itself.

use std::collections::HashMap;
use std::sync::Arc;

use captain_core::{Ask, AskKind, Task, TaskIntent};
use captain_protocol::{AskReason, CaptainError, ErrorCode};
use serde_json::Value;

use super::ShipTrees;
use super::landing::STOP_WAIT;
use super::left_standing::standing;
use super::outgrown::{BACK_NOTE, FROM, NEEDS_YOU, Trouble};
use super::pr_buttons::{failed, repo_of};
use crate::domains::git::send_back::SendBack;
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::pr_key_of;
use crate::domains::subscriptions::service::Observed;
use crate::runtime::Phase;

/// The desktop card shows these in the person's language and sends these words.
pub const RERUN: &str = "Run the checks again";
pub const FIX: &str = "Let its agent fix it";
pub const MINE: &str = "Leave it to me";
/// Starts the note of checks that run again because the person said so.
const RERUN_NOTE: &str = "The person had the failed checks of its PR run again";
/// Where the person's words stand in the data of the news they are about.
const FROM_PERSON: &str = "fromPerson";
/// Starts the key of an answer among the news that is not dealt with yet.
const ANSWER: &str = "answer ";
/// What failed checks end with, for GitHub's list of runs.
const ENDED_RED: &str = r#".workflow_runs[] | select(.conclusion == "failure" or .conclusion == "timed_out" or .conclusion == "cancelled" or .conclusion == "startup_failure") | .id"#;

/// The suggested one first. When agents tried and it still fails, once more is rarely the answer.
pub(super) const fn options(trouble: Trouble, tried: bool) -> &'static [&'static str] {
    match (trouble, tried) {
        (Trouble::Ci, false) => &[RERUN, FIX, MINE],
        (Trouble::Ci, true) => &[FIX, RERUN, MINE],
        _ => &[FIX, MINE],
    }
}

/// Whether an answer on `ask`, typed words too, is dealt with here.
#[must_use]
pub fn is_ours(ask: &Ask) -> bool {
    ask.kind == AskKind::Event
        && ask.author == "system"
        && ask.is_for(AskReason::PrNeedsYou)
        && ask.options.iter().any(|o| o == FIX)
}

/// What the card tells of, by the words of `Trouble::said` and of the source.
fn trouble_of(body: &str) -> Option<Trouble> {
    let line = body.split_once(NEEDS_YOU)?.1.lines().next()?;
    let line = line.split(", and its agent").next()?;
    Some(if line.contains("CI fail") {
        Trouble::Ci
    } else if line.contains("conflict") {
        Trouble::Conflict
    } else if line.contains("reported a failure") || line.contains("comment by") {
        Trouble::Report
    } else {
        Trouble::Review
    })
}

/// Whether the checks at `sha` ran again because the person said so, and nothing was done since.
pub(super) fn ran_for_person(log: &[String], sha: &str) -> bool {
    let of_pr = |t: &&String| {
        [BACK_NOTE, NEEDS_YOU, RERUN_NOTE]
            .iter()
            .any(|w| t.contains(w))
    };
    let last = log.iter().rfind(of_pr);
    last.and_then(|t| t.split_once(RERUN_NOTE)?.1.split_once(FROM))
        .is_some_and(|(_, at)| sha.starts_with(at))
}

/// What the person said to do about `o`, for its agent.
pub(super) fn from_person(o: &Observed) -> Option<String> {
    let said = o.change.data.get(FROM_PERSON)?.as_str()?;
    Some(if said == FIX {
        "The person was asked about this and wants you to mend it, so leaving it as it is does not answer them. If you cannot, ask (`capi ask create`) and say what stands in the way.".to_owned()
    } else {
        format!("The person was asked about this and says:\n{said}")
    })
}

impl ShipTrees {
    /// The answered ones among `asks` that are such cards.
    pub(super) fn pr_answers(&self, asks: &[String]) -> Vec<Ask> {
        asks.iter()
            .filter_map(|id| self.store.query(|c| c.ask_get(id)).ok())
            .map(|got| got.ask)
            .filter(is_ours)
            .collect()
    }

    /// Those that the last daemon did not get to.
    pub(super) async fn finish_pr_answers(self: Arc<Self>, asks: Vec<Ask>) {
        let mut phase = self.rt.watch_phase();
        let _ = phase.wait_for(|p| *p != Phase::Starting).await;
        for a in asks {
            self.do_as_told(&a).await;
        }
    }

    pub(super) async fn do_as_told(self: &Arc<Self>, ask: &Ask) {
        if let Err(e) = Box::pin(self.act_on(ask)).await {
            tracing::error!(ask = ask.id, error = %e, "an answer about a PR was not acted on");
        }
    }

    async fn act_on(self: &Arc<Self>, ask: &Ask) -> Result<(), CaptainError> {
        let said = ask.answer.as_deref().map(str::trim).unwrap_or_default();
        let url = ask.body.lines().find(|l| l.starts_with("https://"));
        let (Some(id), Some(url), Some(trouble)) = (&ask.task_id, url, trouble_of(&ask.body))
        else {
            return Ok(());
        };
        let task = self.store.query(|c| c.task_get(id))?.task.task;
        if said.is_empty() || said == MINE || task.archived_at.is_some() {
            return Ok(());
        }
        if said == RERUN {
            return match self.run_again(&task, url).await {
                Ok(()) => Ok(()),
                Err(e) => self.card(
                    &task,
                    &format!(
                        "{NEEDS_YOU}its CI fails, and the checks could not be run again. {}\nSay what to do, or fix the PR yourself.\n{url}",
                        e.body.message
                    ),
                    &[FIX, MINE],
                    AskReason::PrNeedsYou,
                ),
            };
        }
        let now = self.store.query(|c| standing(c, url, trouble))?;
        if let Some(mut o) = now.filter(|_| task.intent == TaskIntent::Done) {
            o.change.data.insert(FROM_PERSON.into(), Value::from(said));
            // The card is gone: the answer is kept until it is dealt with, also where the network is
            // away for now or this daemon stops.
            let since = ask.answered_at.as_deref().unwrap_or_default();
            let key = format!("{ANSWER}{}", ask.id);
            if self.news.get(&key).is_none() {
                let news = HashMap::from([(key, o.to_event(since))]);
                self.keep_news(&news);
                self.act_on_news(news);
            }
            return Ok(());
        }
        if said == FIX {
            return self.note(id, format!("Nothing is left to mend on its PR: {url}"));
        }
        // It is over, or an agent is at the task: the person's words count all the same.
        let back = SendBack {
            rt: &self.rt,
            store: &self.store,
            stop_wait: STOP_WAIT,
        };
        let note = format!(
            "[capi] The person was asked about the PR of task {id}, {url}, and says:\n{said}\n\nDo that, then hand the task over as before."
        );
        let log = format!("The person said what to do about its PR: {said}");
        back.send(&task, log, &note).await.map(|_| ())
    }

    /// Has GitHub run the failed jobs at the PR's commit again.
    async fn run_again(&self, task: &Task, url: &str) -> Result<(), CaptainError> {
        let gone = |why: &str| CaptainError::new(ErrorCode::NotFound, why.to_owned());
        let key = pr_key_of(url).ok_or_else(|| gone("It is not on github.com."))?;
        let seen = self.store.query(|c| last_seen(c, &key))?;
        let sha = seen
            .map(|s| s.head_sha)
            .ok_or_else(|| gone("GitHub has not said yet how it stands."))?;
        let repo = repo_of(url).unwrap_or_default();
        let runs = format!("repos/{repo}/actions/runs?head_sha={sha}&per_page=100");
        let out = self
            .gh_on(&task.id, &["api", &runs, "--jq", ENDED_RED])
            .await?;
        if out.code != 0 {
            return Err(failed(&out));
        }
        let mut any = false;
        for id in out.stdout.split_whitespace() {
            let path = format!("repos/{repo}/actions/runs/{id}/rerun-failed-jobs");
            let out = self
                .gh_on(&task.id, &["api", "--method", "POST", &path])
                .await?;
            if out.code != 0 {
                return Err(failed(&out));
            }
            any = true;
        }
        if !any {
            return Err(gone(
                "None of the failed checks is a GitHub Actions job, and only those can be started from here.",
            ));
        }
        let at = sha.get(..12).unwrap_or(&sha);
        self.note(&task.id, format!("{RERUN_NOTE}{FROM}{at}"))?;
        self.rt.bus.emit(&PrMoved);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_says_what_it_is_about() {
        let of =
            |text: &str| trouble_of(&format!("Task t_1 \"CI fail\" is done. {NEEDS_YOU}{text}"));
        for (text, trouble) in [
            (
                "its CI fails, and its agent changed nothing. It said: a conflict",
                Trouble::Ci,
            ),
            (
                "PR a/b#1: CI failed on 1a2b3c4. An agent already",
                Trouble::Ci,
            ),
            (
                "it conflicts with main in a.rs, and its agent changed nothing.",
                Trouble::Conflict,
            ),
            ("PR a/b#1: conflicts with its base.", Trouble::Conflict),
            (
                "@kim asked for changes, and its agent changed nothing.",
                Trouble::Review,
            ),
            ("PR a/b#1: changes requested by @kim.", Trouble::Review),
            (
                "@checks reported a failure, and its agent changed nothing.",
                Trouble::Report,
            ),
        ] {
            assert_eq!(of(text), Some(trouble), "{text}");
        }
        assert_eq!(trouble_of("Its PR no longer passes"), None);
    }

    #[test]
    fn checks_the_person_had_run_again_are_looked_at_once_more() {
        let ran = format!("note: {RERUN_NOTE}{FROM}0123456789ab");
        let card = format!("note: {NEEDS_YOU}its CI fails");
        let log = [card.clone(), ran.clone(), "evidence: x".into()];
        assert!(ran_for_person(&log, "0123456789abcdef"));
        assert!(!ran_for_person(&log, "fedcba9876543210"), "a newer commit");
        assert!(!ran_for_person(&[ran, card], "0123456789abcdef"));
    }
}
