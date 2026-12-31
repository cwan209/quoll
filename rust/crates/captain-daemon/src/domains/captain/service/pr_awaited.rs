//! The PR whose checks the person waits for: they said so in the chat, or it is the one thing the
//! last list of PRs left open.

use std::path::Path;

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{CaptainMessage, CaptainMessageKind, Core, Origin};
use captain_protocol::CaptainError;

use super::pr::{DONE, row_of};
use super::pr_green::{Due, Green};
use super::pr_list::{AT_HAND_MS, LOOK_BACK, PASSED, how, prs_named};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::awaits_checks;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::PrStatus;
use crate::domains::subscriptions::pr_links::prs_in;
use crate::domains::subscriptions::service::fence;

/// Whether the open PR `key`, whose checks passed at `at`, is what the person waited for: the list
/// was sent before that, and named no other PR that can be merged. #5 was to be merged "once its
/// checks pass", and nobody said when they had (real Claude, 12/25). With more to merge the next
/// list says it.
pub(super) fn is_awaited(
    c: &Core,
    list: &CaptainMessage,
    key: &str,
    at: i64,
) -> Result<bool, CaptainError> {
    let ready = |pr: &PrStatus| {
        pr.state == "OPEN" && pr.review.as_deref() != Some("CHANGES_REQUESTED") && how(pr) == PASSED
    };
    if ms_from_iso(&list.created_at).is_none_or(|sent| at <= sent)
        || !last_seen(c, key)?.is_some_and(|pr| ready(&pr))
    {
        return Ok(false);
    }
    for other in prs_named(c, &list.body)? {
        if other != key && last_seen(c, &other)?.is_some_and(|pr| ready(&pr)) {
            return Ok(false);
        }
    }
    Ok(true)
}

const WAITS: &str = "and the person waits for that.";

const DOUBT: &str = "Read in the chat what that was about; words that name another repository are about another PR, also when none there has that number. If it was another PR, their order holds: do what they asked for now, and tell them in one line. If it was this PR too, leave it as it is and write nothing.";

/// Such a failure was told to nobody: the ordered PR stayed open without a word (real Claude, 12/30).
const FAILED_IN_DOUBT: &str = "Read in the chat what that was about; words that name another repository are about another PR, also when none there has that number. If it was another PR, their order for this one waits on: tell them now, in one line, that the checks failed, and who is at it or, when nobody is, ask whether you should fix it. If it was this PR too, or they know that its checks failed, write nothing. You hear again when they pass: do nothing else before that.";

fn passed(key: &str) -> String {
    format!("The checks of {key} have passed, {WAITS}")
}

fn failed(key: &str) -> String {
    format!("The checks of {key} have failed, {WAITS}")
}

/// It was merged or closed before its checks passed. A source forgets some PRs then: `how` they
/// ended is not always known.
fn over(key: &str, how: Option<&PrStatus>) -> String {
    let how = how.map_or("is merged or closed", self::how);
    format!("{key} {how}, before its checks passed, {WAITS}")
}

/// Whether an order to merge one of the PRs `keys` is kept until its checks have passed.
pub(in crate::domains) fn is_ordered(keys: &[&String], home: &Path, now_ms: i64) -> bool {
    if keys.is_empty() {
        return false;
    }
    let orders = Green::new(home);
    keys.iter().any(|key| orders.keeps(key, now_ms))
}

/// Whether the person waits for the checks of one of the PRs `keys`: they said so in the chat lately,
/// or an order for one is kept until then. A click on "all three" names none, and two PRs were merged
/// 151 s after green, when the person wrote something else (real Claude, 12/26).
pub(in crate::domains) fn is_waited_for(
    c: &Core,
    keys: &[&String],
    home: &Path,
    now_ms: i64,
) -> Result<bool, CaptainError> {
    if keys.is_empty() {
        return Ok(false);
    }
    if is_ordered(keys, home, now_ms) {
        return Ok(true);
    }
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    let lately =
        |m: &&CaptainMessage| ms_from_iso(&m.created_at).is_some_and(|at| now_ms - at < AT_HAND_MS);
    let theirs =
        |m: &&CaptainMessage| m.origin == Origin::User && m.kind == CaptainMessageKind::UserText;
    let mut said = page.items.iter().rev().take_while(lately).filter(theirs);
    Ok(said.any(|m| keys.iter().any(|key| awaits_checks(&m.body, key))))
}

/// What the chat agent reads when the checks of the PR `key` ended at `at`, or the PR itself, after
/// the person asked in the chat to hear it. Passed or over is told once for each time they ask, and
/// failed once before that: nobody said so, and they went on waiting (exploratory test, 12/25).
/// `None` when they did not ask.
/// They may pass twice for one order, when main went into the PR in between: said once, it was never merged, and
/// the PR on top of it neither (real Claude, 12/31). So a kept order hears of each time.
/// `kept`: the message or card with an order kept for then, whether or not it names the PR.
pub(super) fn asked_for(
    c: &Core,
    key: &str,
    at: i64,
    kept: Option<&Due>,
) -> Result<Option<String>, CaptainError> {
    let ordered = |m: &CaptainMessage| {
        kept.is_some_and(|d| m.id == d.source || m.body.starts_with(&row_of(&d.source)))
    };
    let doubt = kept.and_then(|d| d.doubt.as_deref());
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    let (passed, failed) = (passed(key), failed(key));
    let (mut told_failed, mut ran_again, mut by_quoll) = (false, false, false);
    for m in page.items.iter().rev() {
        if m.kind == CaptainMessageKind::Event {
            by_quoll |= m.body.starts_with(DONE) && prs_in(&m.body).iter().any(|(k, _)| k == key);
        }
        if m.kind != CaptainMessageKind::UserText {
            continue;
        }
        let ended = m.body.contains(WAITS) && m.body.contains(&format!("{key} is "));
        let before = ms_from_iso(&m.created_at).is_some_and(|said| said < at);
        if ended || m.body.contains(&passed) && !(before && kept.is_some()) {
            return Ok(None);
        }
        ran_again |= m.body.contains(&passed);
        told_failed |= !ran_again && m.body.contains(&failed);
        if m.origin != Origin::User || !before || !(awaits_checks(&m.body, key) || ordered(m)) {
            continue;
        }
        let pr = last_seen(c, key)?;
        let (news, then) = match pr.as_ref().filter(|pr| pr.state == "OPEN") {
            // Quoll carried out what they asked for, and says so itself.
            None if by_quoll => return Ok(None),
            None => (
                over(key, pr.as_ref()),
                "Tell them now, in one line: nothing is left to wait for.",
            ),
            Some(open) => match open.checks.as_deref() {
                Some("SUCCESS") => (
                    match how(open) {
                        PASSED => passed,
                        other => format!("{passed} But it {other}."),
                    },
                    "Tell them now, in one line, and do what else they asked for then.",
                ),
                Some("FAILURE" | "ERROR") if !told_failed => (
                    failed,
                    "Tell them now, in one line, and who is at it or, when nobody is, ask whether you should fix it. You hear again when they pass: do nothing else they asked for before that.",
                ),
                // They ran again since: the next time they end counts.
                _ => return Ok(None),
            },
        };
        let order = fence("the person", &m.body, 600);
        let Some(doubt) = doubt.filter(|_| ordered(m)) else {
            return Ok(Some(format!("{news} They wrote:\n{order}\n{then}")));
        };
        let then = if news == self::passed(key) {
            DOUBT
        } else if news == self::failed(key) {
            FAILED_IN_DOUBT
        } else {
            return Ok(None);
        };
        return Ok(Some(format!(
            "{news} They wrote:\n{order}\nAnd since then:\n{}\n{then}",
            fence("the person", doubt, 600)
        )));
    }
    Ok(None)
}
