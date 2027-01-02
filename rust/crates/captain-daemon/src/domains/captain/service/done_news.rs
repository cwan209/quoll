//! "Done" and "its checks still run" in one message made the person look again themselves: half of
//! 18 such messages in a day (real Claude, 12/23), and when the checks had passed nobody said so.
//! Captain hears that a task is done together with the result of its PR's checks, or after a while
//! without one, and then once more when they have passed. Only this news waits, not the task.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{CaptainMessage, CaptainMessageKind, Core, Origin, Task, TaskIntent};
use captain_protocol::CaptainError;
use serde::{Deserialize, Serialize};

use super::Captain;
use super::chosen;
use super::part_pr::{STILL_CHECKED, whole_in_check};
use super::pr_github::look;
use super::pr_list::{LOOK_BACK, beside_news};
use super::reviewed::no_answer_yet;
use super::together::Ready;
use crate::clock::ms_from_iso;
use crate::domains::asks::goes_on::still_asked;
use crate::domains::code::service::Code;
use crate::domains::git::Worktrees;
use crate::domains::git::repo_guard::repo_dir;
use crate::domains::git::ship::recheck::pending;
use crate::domains::git::ship::{ShipTrees, auto_pr};
use crate::domains::report::Report;
use crate::domains::sources::pr_checks::{has_checks, newest_pr};
use crate::domains::verify::service::one_unseen;
use crate::domains::workspace_config::PullRequestMode;
use crate::files::keep_json;
use crate::own_lock::{self, OwnGuard};

const TICK: Duration = Duration::from_secs(5);
/// Shipping opens the PR right after the check. Without one by now, none is coming.
const PR_COMES_MS: i64 = 30_000;
/// GitHub names a check once it has begun, and the PR is read every minute then. One on top of
/// another PR may get none at all.
pub(super) const CHECKS_BEGIN_MS: i64 = 150_000;
/// Checks that have not passed after a day will not be news any more.
const FORGET_MS: i64 = 24 * 3_600_000;
/// The PR of the last part is told of after the last check of the whole, unless that takes longer.
const WHOLE_MS: i64 = 30 * 60_000;
/// The delivery hears of the finished task at the same moment as this news: no sooner is it known
/// that no PR is to come.
const DELIVERY_BEGINS_MS: i64 = 2_000;
const NOT_SENT: &str =
    " Its PR is not there yet: Quoll goes on trying by itself, also without the person.";
const LIST_IT: &str = "Bring your list of PRs up to date with it (`capi captain say --pr-list`): the link, and that it can be merged. No other step.";
const NONE_RAN: &str = "No check has run on its PR: this repository skips them on a draft. Do not say that they passed. They run once the person asks to merge it, before it is merged:";

/// Whether the PR was there when the person was told that the task is done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Sent {
    #[default]
    Yes,
    NotYet,
}

/// Kept on disk: the news must outlive a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Held {
    /// The plain news.
    text: String,
    since_ms: i64,
    /// Captain knows that the task is done, not that the checks passed.
    told: bool,
    /// Told while its PR was still to come: that it is there now is news too.
    #[serde(default)]
    sent: Sent,
    /// No CI looks at its PR: the news waits only while Captain checks again what it merged in
    /// (`git/ship/recheck.rs`).
    #[serde(default)]
    no_ci: bool,
    /// Nothing about its PR is waited for.
    #[serde(default)]
    plain: bool,
    /// The small tasks of one message, whose news comes together (`together.rs`).
    #[serde(default)]
    with: Vec<String>,
    /// The first PR of a part, by its address: news of its own (`part_pr.rs`).
    #[serde(default)]
    part: Option<String>,
}

impl Held {
    pub(super) const fn since_ms(&self) -> i64 {
        self.since_ms
    }

    pub(super) fn with(&self) -> &[String] {
        &self.with
    }

    /// What still waits once this was told with `not_sent`: a push behind a slow hook, or one that
    /// waited for the network, arrived and nobody heard of it (exploratory test, 1/1).
    fn until_sent(&self, not_sent: &str) -> Option<Self> {
        (!not_sent.is_empty() && !self.plain).then(|| Self {
            told: true,
            sent: Sent::NotYet,
            ..self.clone()
        })
    }
}

/// How the task's PR stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pr {
    None,
    /// GitHub has named no check of it.
    Unchecked(String),
    Running(String),
    Failed(String),
    Passed(String),
    /// It is a draft, and none of its checks looks at one (exploratory test, 1/1).
    Skipped(String),
    /// Merged or closed: the person was there.
    Over,
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Wait,
    Drop,
    /// The last word.
    Say(String),
    /// And once more when the checks have passed.
    SayAndFollow(String),
}

/// The same where no CI runs: `open` while something merged in is not checked yet.
fn next_unchecked(held: &Held, age_ms: i64, wait_ms: i64, open: bool) -> Next {
    let plain = &held.text;
    match open {
        false => Next::Say(plain.clone()),
        true if age_ms < wait_ms => Next::Wait,
        true => Next::Say(format!(
            "{plain} Other work was merged into its PR after its check, and the two together are not checked yet: do not call it checked."
        )),
    }
}

/// What to do about `held` now that its PR stands like `pr`.
fn next(held: &Held, age_ms: i64, wait_ms: i64, pr: &Pr) -> Next {
    let plain = &held.text;
    if held.told {
        return match pr {
            Pr::Passed(url) if held.sent == Sent::NotYet => Next::Say(format!(
                "The PR that was not there yet when you told the person is open now, and its checks have passed: {url}. {plain}\n{LIST_IT}"
            )),
            Pr::Running(url) | Pr::Unchecked(url) if held.sent == Sent::NotYet && held.no_ci => {
                Next::Say(format!(
                    "The PR that was not there yet when you told the person is open now: {url}. No checks run on it. {plain}\n{LIST_IT}"
                ))
            }
            Pr::Passed(url) => Next::Say(format!(
                "The checks of {url} have passed; you told the person before that they were not through. {plain}\n{LIST_IT}"
            )),
            Pr::Skipped(url) => Next::Say(format!("{NONE_RAN} {url}")),
            Pr::Over => Next::Drop,
            _ if age_ms > FORGET_MS => Next::Drop,
            _ => Next::Wait,
        };
    }
    match pr {
        Pr::Passed(url) => Next::Say(format!("{plain} The checks of its PR passed: {url}")),
        Pr::Skipped(url) => Next::Say(format!("{plain} {NONE_RAN} {url}")),
        // Merged or closed meanwhile, a part's PR belongs in no list.
        Pr::Over if held.part.is_some() => Next::Drop,
        Pr::Over => Next::Say(plain.clone()),
        Pr::Unchecked(_) if held.part.is_some() && age_ms >= CHECKS_BEGIN_MS.min(wait_ms) => {
            Next::Say(plain.clone())
        }
        Pr::None if age_ms >= PR_COMES_MS.min(wait_ms) => Next::Say(plain.clone()),
        Pr::Running(url) | Pr::Unchecked(url) if age_ms >= wait_ms => Next::SayAndFollow(format!(
            "{plain} The checks of its PR still run: {url}. You hear when they have passed."
        )),
        Pr::Failed(url) if age_ms >= wait_ms => Next::SayAndFollow(format!(
            "{plain} But the checks of its PR failed: {url}. Its agent gets that, or the person a card: do not call it ready to merge. You hear when they have passed."
        )),
        _ => Next::Wait,
    }
}

/// How the newest PR Captain opened for the task stands, as the sources last saw it, and the commit
/// it was at then.
fn pr_of(c: &Core, task_id: &str) -> Result<(Pr, String), CaptainError> {
    let Some((url, newest)) = newest_pr(c, task_id)? else {
        return Ok((Pr::None, String::new()));
    };
    let head = newest.as_ref().map(|s| s.head_sha.clone());
    let pr = match newest {
        Some(s) if s.state != "OPEN" => Pr::Over,
        Some(s) => match s.checks.as_deref() {
            Some("SUCCESS") => Pr::Passed(url),
            Some("FAILURE" | "ERROR") => Pr::Failed(url),
            Some(_) => Pr::Running(url),
            None => Pr::Unchecked(url),
        },
        None => Pr::Running(url),
    };
    Ok((pr, head.unwrap_or_default()))
}

/// The source knows only GitHub's sum of the checks, which is "passed" when all were skipped.
async fn passed(url: String) -> Pr {
    match look(&url).await {
        Ok(now) if now.is_unchecked_draft() => Pr::Skipped(url),
        _ => Pr::Passed(url),
    }
}

/// The task has commits since that look: the result is about older work, and a merged PR is not
/// the one that brings them (real Claude, 12/23: "passed" one second after a push).
fn outdated(pr: Pr) -> Pr {
    match pr {
        Pr::Passed(url)
        | Pr::Skipped(url)
        | Pr::Failed(url)
        | Pr::Running(url)
        | Pr::Unchecked(url) => Pr::Running(url),
        Pr::Over | Pr::None => Pr::None,
    }
}

/// News that waits, by task.
#[derive(Debug, Default)]
pub(super) struct Waiting {
    news: Mutex<Option<BTreeMap<String, Held>>>,
    worktrees: OnceLock<Arc<Worktrees>>,
    code: OnceLock<Arc<Code>>,
    report: OnceLock<Arc<Report>>,
    ship: OnceLock<Arc<ShipTrees>>,
}

impl Waiting {
    pub(super) fn worktrees(&self) -> Option<&Arc<Worktrees>> {
        self.worktrees.get()
    }

    pub(super) fn code(&self) -> Option<&Arc<Code>> {
        self.code.get()
    }

    pub(super) fn report(&self) -> Option<&Arc<Report>> {
        self.report.get()
    }

    fn lock(&self) -> OwnGuard<'_, Option<BTreeMap<String, Held>>> {
        own_lock::lock(&self.news)
    }
}

impl Captain {
    pub fn plug_worktrees(&self, worktrees: &Arc<Worktrees>) {
        let _ = self.done_news.worktrees.set(Arc::clone(worktrees));
    }

    pub fn plug_code(&self, code: &Arc<Code>) {
        let _ = self.done_news.code.set(Arc::clone(code));
    }

    pub fn plug_report(&self, report: &Arc<Report>) {
        let _ = self.done_news.report.set(Arc::clone(report));
    }

    pub fn plug_ship(&self, ship: &Arc<ShipTrees>) {
        let _ = self.done_news.ship.set(Arc::clone(ship));
    }

    /// Whether the PR of the task or of a part of it is still to come. "Done; I do not see its PR yet"
    /// left the person with nothing to do next, three times in one morning (real Claude, 1/1).
    fn pr_to_come(&self, task_id: &str) -> bool {
        let Some(ship) = self.done_news.ship.get() else {
            return false;
        };
        let found = self.store.query(|c| {
            let all = c.worktrees_in_subtree(task_id)?;
            Ok(all.into_iter().map(|w| w.task_id).collect::<Vec<_>>())
        });
        ship.is_on_its_way(&found.unwrap_or_default())
    }

    pub(super) fn with_waiting<T>(&self, f: impl FnOnce(&mut BTreeMap<String, Held>) -> T) -> T {
        let file = self.opts.home.join("captain-done-news.json");
        let mut kept = self.done_news.lock();
        let map = kept.get_or_insert_with(|| {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            serde_json::from_str(&text).unwrap_or_default()
        });
        let before = map.clone();
        let out = f(map);
        if *map != before
            && let Err(e) = keep_json(&file, map, false)
        {
            tracing::warn!(error = %e, "could not keep Quoll's waiting news");
        }
        out
    }

    pub(super) fn waits_untold(&self, task_id: &str) -> bool {
        self.with_waiting(|w| w.get(task_id).is_some_and(|h| !h.told))
    }

    /// Whether such news about the task waits.
    pub(super) fn done_is_held(&self, task_id: &str) -> bool {
        self.with_waiting(|w| w.contains_key(task_id))
    }

    /// What the news that a task is done also says: its open question, comments without an answer, a
    /// point nobody could check, what was decided without the person, and that the person said to merge it then.
    pub(super) fn left_open(&self, task_id: &str) -> String {
        self.store
            .query(|c| {
                Ok(still_asked(c, task_id)?
                    + &no_answer_yet(c, task_id)?
                    + &one_unseen::told(c, task_id)?
                    + &chosen::told(c, task_id)?)
            })
            .unwrap_or_default()
            + &self.to_merge(task_id).unwrap_or_default()
    }

    /// Whether the person said to merge its PR.
    fn may_be_merged(&self, task_id: &str) -> bool {
        self.to_merge(task_id).is_ok_and(|s| !s.is_empty())
    }

    /// Whether the news that a task is done waits: for the checks of its PR, or for the other small
    /// tasks of the same message.
    pub(super) fn hold_done(&self, task_id: &str, text: &str) -> bool {
        let no_ci = self.waits_for_checks(task_id);
        let with = self.small_ones_with(task_id);
        if no_ci.is_none() && with.is_empty() {
            return false;
        }
        let held = Held {
            text: text.to_owned(),
            since_ms: self.rt.clock.now_ms(),
            told: false,
            sent: Sent::Yes,
            no_ci: no_ci.unwrap_or(false),
            plain: no_ci.is_none(),
            with,
            part: None,
        };
        self.with_waiting(|w| w.insert(task_id.to_owned(), held));
        true
    }

    /// Whether the news of the first PR of a part, at `url`, waits for its checks: "waiting for you:
    /// one PR, its CI still runs" came 79 s before "it can be merged" (real Claude, 12/28).
    pub(super) fn hold_part(&self, task_id: &str, url: &str, text: &str) -> bool {
        let checked = self.checks_expected(task_id);
        let Some((_, no_ci)) = checked else {
            return false;
        };
        if no_ci && !self.waits_for_the_whole(task_id) {
            return false;
        }
        let held = Held {
            text: text.to_owned(),
            since_ms: self.rt.clock.now_ms(),
            told: false,
            sent: Sent::Yes,
            no_ci,
            plain: false,
            with: Vec::new(),
            part: Some(url.to_owned()),
        };
        self.with_waiting(|w| w.insert(task_id.to_owned(), held));
        true
    }

    fn waits_for_the_whole(&self, task_id: &str) -> bool {
        let found = self.store.query(|c| whole_in_check(c, task_id));
        found.unwrap_or(false)
    }

    /// `None`: it does not. Whether no CI looks at its PR; that it is opened is waited for all the same.
    fn waits_for_checks(&self, task_id: &str) -> Option<bool> {
        let (task, no_ci) = self.checks_expected(task_id)?;
        if task.parent_id.is_some() {
            return None;
        }
        Some(no_ci)
    }

    /// The task, and whether no CI looks at its PR. `None` where nothing waits for checks.
    fn checks_expected(&self, task_id: &str) -> Option<(Task, bool)> {
        if self.opts.done_wait_ms == 0 || auto_pr(&self.rt.config) == PullRequestMode::Off {
            return None;
        }
        let found = self.store.query(|c| {
            let task = c.task_get(task_id)?.task.task;
            // Named by the worktree: a task that names no repository works in the only one.
            let (worked_in, at) = c
                .worktree_for_task(&task.id)?
                .map(|w| (w.repo, w.path))
                .unzip();
            let repo = worked_in.or_else(|| task.repo.clone());
            Ok((task, repo, at))
        });
        let Ok((task, Some(repo), at)) = found else {
            return None;
        };
        // The person's own checkout can be days behind origin; the task's began at the newest.
        let theirs = repo_dir(Path::new(&self.opts.workspace), &repo);
        let no_ci = !has_checks(&theirs) && !at.is_some_and(|p| has_checks(Path::new(&p)));
        Some((task, no_ci))
    }

    pub(super) fn start_done_news(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        let shutdown = self.rt.shutdown.clone();
        let mut advanced = self.rt.clock.advanced();
        let h = tokio::spawn(async move {
            let mut t = tokio::time::interval(TICK);
            loop {
                tokio::select! {
                    () = shutdown.cancelled() => break,
                    _ = t.tick() => {}
                    r = advanced.changed() => if r.is_err() { break },
                }
                let Some(me) = me.upgrade() else { break };
                if me.news_waits() {
                    continue;
                }
                me.say_list_later();
                me.say_done_news().await;
                me.say_list_moved().await;
                me.say_merge_now().await;
            }
        });
        self.keep(h);
    }

    /// What the news says of a delivery that still goes on. `None`: it waits for it.
    fn delivery_of(&self, id: &str, held: &Held, now: i64) -> Option<&'static str> {
        if held.part.is_some() || held.told {
            return Some("");
        }
        let (wait_ms, says) = if self.pr_to_come(id) {
            (self.opts.done_wait_ms, NOT_SENT)
        } else {
            (DELIVERY_BEGINS_MS, "")
        };
        (now - held.since_ms >= wait_ms).then_some(says)
    }

    async fn say_done_news(&self) {
        let held = self.with_waiting(|w| w.clone());
        // Off, Captain hears it when it is back.
        if held.is_empty() || self.live().is_none() {
            return;
        }
        let now = self.rt.clock.now_ms();
        let mut together = Vec::new();
        for (id, h) in held {
            let in_check = h.part.is_some() && self.waits_for_the_whole(&id);
            if in_check && now - h.since_ms < WHOLE_MS {
                continue;
            }
            let Some(not_sent) = self.delivery_of(&id, &h, now) else {
                continue;
            };
            let open_too =
                self.left_open(&id) + if in_check { STILL_CHECKED } else { "" } + not_sent;
            let found = self.store.query(|c| {
                let done = c.task_get(&id)?.task.task.intent == TaskIntent::Done;
                // Taken up again, it will be done again.
                let repo = c.worktree_for_task(&id)?.map(|w| w.repo);
                Ok(if done {
                    Some((pr_of(c, &id)?, repo, h.no_ci && pending(c, &id)?))
                } else {
                    None
                })
            });
            let step = match found {
                Ok(Some(_)) if h.plain => Next::Say(h.text.clone()),
                Ok(Some((_, _, open))) if h.no_ci && h.sent == Sent::Yes => {
                    next_unchecked(&h, now - h.since_ms, self.opts.done_wait_ms, open)
                }
                Ok(Some(((pr, seen_at), repo, _))) => {
                    let old = match (self.done_news.worktrees.get(), repo) {
                        (Some(w), Some(repo)) if !seen_at.is_empty() => {
                            w.ahead_of_pr(Path::new(&repo), &id, &seen_at).await
                        }
                        _ => false,
                    };
                    let pr = match pr {
                        pr if old => outdated(pr),
                        Pr::Passed(url) => Box::pin(passed(url)).await,
                        pr => pr,
                    };
                    next(&h, now - h.since_ms, self.opts.done_wait_ms, &pr)
                }
                // A part taken up again before anybody heard of its PR: still to be told.
                Ok(None) if h.part.is_some() && now - h.since_ms < FORGET_MS => Next::Wait,
                Ok(None) => Next::Drop,
                Err(e) => {
                    tracing::warn!(task = id, error = %e, "news about a finished task dropped");
                    Next::Drop
                }
            };
            let (text, then) = match step {
                Next::Wait => continue,
                Next::Drop => (None, None),
                Next::Say(text) => (Some(text), h.until_sent(not_sent)),
                Next::SayAndFollow(text) => {
                    let told = Held {
                        told: true,
                        ..h.clone()
                    };
                    (Some(text), Some(told))
                }
            };
            let output = match &text {
                // Told before that it is done, they have seen it.
                Some(_) if !h.told => self.output_of(&id).await,
                _ => String::new(),
            };
            let merges = self.may_be_merged(&id);
            if let Some(text) = &text
                && !merges
                && !h.told
                && !h.with.is_empty()
            {
                together.push(Ready {
                    text: format!("{text}{open_too}{output}"),
                    id,
                    held: h,
                    then,
                });
                continue;
            }
            if let Some(text) = text {
                let more = open_too
                    + &output
                    + &self.beside_the_merge(&id, &h)
                    + &self.unread_lists(&text);
                if !self.tell_kept(&text, &more, h.since_ms).await {
                    continue;
                }
                self.told_beside(&id, &h);
            }
            self.was_told(id, &h, then);
        }
        self.tell_together(together, now).await;
    }

    pub(super) fn unread_lists(&self, text: &str) -> String {
        let found = self.store.query(|c| beside_news(c, text));
        found.unwrap_or_default()
    }

    /// Not one that came while Captain was told.
    pub(super) fn was_told(&self, id: String, held: &Held, then: Option<Held>) {
        self.with_waiting(|w| {
            if w.get(&id) == Some(held) {
                match then {
                    Some(told) => w.insert(id, told),
                    None => w.remove(&id),
                };
            }
        });
    }

    /// Tells news that is kept on disk since `since_ms`; the caller forgets it only on true. Forgotten
    /// first, it was lost when the daemon stopped just then, and nobody merged what the person was
    /// promised (exploratory test, 12/25). One that stopped after telling does not tell it twice.
    pub(super) async fn tell_kept(&self, text: &str, more: &str, since_ms: i64) -> bool {
        let page = self.store.query(|c| {
            c.captain_history(&CaptainHistoryParams {
                limit: Some(LOOK_BACK),
                cursor: None,
            })
        });
        let heard = |m: &CaptainMessage| {
            m.kind == CaptainMessageKind::UserText
                && m.body.contains(text)
                && ms_from_iso(&m.created_at).is_some_and(|at| at >= since_ms)
        };
        page.is_ok_and(|p| p.items.iter().any(heard))
            || self.notify(Origin::Agent, &format!("{text}{more}")).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: i64 = 600_000;

    fn held(told: bool) -> Held {
        Held {
            text: "Task t_1 \"Cart\" is now done (by run r_1).".into(),
            since_ms: 0,
            told,
            sent: Sent::Yes,
            no_ci: false,
            plain: false,
            with: Vec::new(),
            part: None,
        }
    }

    #[test]
    fn the_pr_of_a_part_is_told_once_it_can_be_merged() {
        let url = || "https://github.com/a/b/pull/1".to_owned();
        let part = Held {
            part: Some(url()),
            ..held(false)
        };
        let at = |age: i64, pr: &Pr| next(&part, age, WAIT, pr);
        assert_eq!(at(1000, &Pr::Running(url())), Next::Wait);
        assert_eq!(at(1000, &Pr::Unchecked(url())), Next::Wait);
        assert!(matches!(at(1000, &Pr::Passed(url())), Next::Say(t) if t.contains("passed")));
        assert_eq!(at(1000, &Pr::Over), Next::Drop);
        // On top of another PR no check may ever begin.
        let plain = Next::Say(part.text.clone());
        assert_eq!(at(CHECKS_BEGIN_MS, &Pr::Unchecked(url())), plain);
        let whole = next(&held(false), CHECKS_BEGIN_MS, WAIT, &Pr::Unchecked(url()));
        assert_eq!(whole, Next::Wait);
    }

    #[test]
    fn without_ci_the_news_waits_for_the_check_of_what_was_merged_in() {
        let at = |age: i64, open: bool| next_unchecked(&held(false), age, WAIT, open);
        assert_eq!(at(1000, true), Next::Wait);
        assert_eq!(at(1000, false), Next::Say(held(false).text));
        let Next::Say(late) = at(WAIT, true) else {
            panic!("the time is up");
        };
        assert!(late.contains("do not call it checked"));
    }

    #[test]
    fn done_and_the_checks_are_one_message() {
        let url = || "https://github.com/a/b/pull/1".to_owned();
        let at = |age: i64, pr: &Pr| next(&held(false), age, WAIT, pr);
        assert_eq!(at(1000, &Pr::Running(url())), Next::Wait);
        assert_eq!(
            at(1000, &Pr::Failed(url())),
            Next::Wait,
            "its agent mends it"
        );
        let Next::Say(both) = at(1000, &Pr::Passed(url())) else {
            panic!("said at once");
        };
        assert!(both.contains("is now done") && both.contains("passed: https://"));
        // No PR comes, or the person merged it already.
        assert_eq!(at(1000, &Pr::None), Next::Wait);
        assert_eq!(at(PR_COMES_MS, &Pr::None), Next::Say(held(false).text));
        assert_eq!(at(1000, &Pr::Over), Next::Say(held(false).text));
        for (pr, says) in [
            (Pr::Running(url()), "still run"),
            (Pr::Failed(url()), "failed"),
        ] {
            let Next::SayAndFollow(text) = at(WAIT, &pr) else {
                panic!("the time is up");
            };
            assert!(text.contains(says), "{text}");
        }
    }

    #[test]
    fn one_more_line_when_they_have_passed() {
        let url = || "https://github.com/a/b/pull/1".to_owned();
        let at = |age: i64, pr: &Pr| next(&held(true), age, WAIT, pr);
        assert_eq!(at(WAIT, &Pr::Running(url())), Next::Wait);
        assert_eq!(at(WAIT, &Pr::Failed(url())), Next::Wait);
        assert!(matches!(at(WAIT, &Pr::Passed(url())), Next::Say(t) if t.contains("have passed")));
        assert_eq!(at(WAIT, &Pr::Over), Next::Drop);
        assert_eq!(at(FORGET_MS + 1, &Pr::Running(url())), Next::Drop);
    }

    #[test]
    fn a_pr_that_came_after_the_news_is_told() {
        let url = || "https://github.com/a/b/pull/1".to_owned();
        assert_eq!(held(false).until_sent(""), None);
        let ci = held(false).until_sent(NOT_SENT).unwrap();
        let at = |h: &Held, pr: &Pr| next(h, WAIT, WAIT, pr);
        assert_eq!(at(&ci, &Pr::None), Next::Wait);
        assert_eq!(at(&ci, &Pr::Running(url())), Next::Wait);
        assert!(matches!(at(&ci, &Pr::Passed(url())), Next::Say(t) if t.contains("open now")));
        let none = Held { no_ci: true, ..ci };
        assert_eq!(at(&none, &Pr::None), Next::Wait);
        assert!(matches!(at(&none, &Pr::Unchecked(url())), Next::Say(t) if t.contains("open now")));
    }

    #[test]
    fn a_repository_without_workflows_has_no_checks() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_checks(dir.path()));
        let flows = dir.path().join(".github/workflows");
        std::fs::create_dir_all(&flows).unwrap();
        assert!(!has_checks(dir.path()));
        std::fs::write(flows.join("ci.yml"), "on: push\n").unwrap();
        assert!(has_checks(dir.path()));
    }
}
