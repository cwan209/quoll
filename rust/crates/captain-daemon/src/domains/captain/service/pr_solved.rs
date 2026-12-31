//! "合了吧，有冲突你解决", from the merge that GitHub refused until the conflict is solved. The words
//! allow both steps after that: the task's commits go to the PR, and the PR is merged. Each took one
//! more click, though a card had said "不再问你" (real Claude, 12/26).

use std::collections::BTreeSet;
use std::path::Path;

use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{Ask, Core, TaskIntent, VerdictResult};
use captain_protocol::{CaptainError, ErrorCode};

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict, gh, merge, row_of, spoken};
use super::pr_green::{Green, Kept, said_after, since, unopposed};
use super::pr_grew::grew;
use crate::domains::captain::pr_words::{
    Action, is_conflict_of, is_the_yes_to_solve, keeps_off, solves_only, speaks_of_conflicts, urls,
    wants_a_say,
};
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::push_to_pr::{is_opened_by_us, went_by_us};
use crate::domains::git::ship::recheck::pending;
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::sees_only;

/// What the chat agent does while the order is kept.
/// "#185 的分支含最新的 main" stood in the task: each merge of another PR meant one more push there and its checks anew,
/// 4 pushes and 11 min; and words that main had got meanwhile were asked about, two of two (real Claude, 12/29).
const HOLDS: &str = "The person's words hold until this PR is merged: no card, neither for the commits nor for the merge. Have the conflict solved in a task of its own whose commits go to this PR (`capi task push-to-pr`; no `--parent`, a subtask cannot push), and once they are there and the checks have passed run this again with the same --words. Say in the task: it is done once GitHub shows no conflict, not once the branch has the newest main, so main is merged in again only when it conflicts again; and what main has got meanwhile stays as it is there, without a question";

/// The same for a PR of Quoll's own, about whose conflicts they said nothing.
const UNTIL: &str = "The person's words hold until this PR is merged: ask nothing about the conflict, on no card. Quoll sees to it in the PR's own task. Once that task is done and the checks have passed, run this again with the same --words";

/// Whether neither the person's words nor the card they answered say what to do about conflicts. On a
/// PR that Quoll opened, or that the person did, "都合了吧" then covers the solution too (Luke, 12/28:
/// "直接合"), but only one that was checked, with green checks, and with nothing else in it. Their own PR
/// cost two cards, one for the push and one for the merge (real Claude, 12/29).
pub(super) fn says_nothing(said: Option<&str>, card: Option<&Ask>) -> bool {
    !said.is_some_and(speaks_of_conflicts) && !card.is_some_and(|a| speaks_of_conflicts(&a.body))
}

/// Whether something else they wrote asks for a say when the PR at `url` has a conflict.
fn has_a_say(c: &Core, url: &str) -> Result<bool, CaptainError> {
    let (items, cards) = since(c)?;
    let mine = (items.iter().rev())
        .filter(|m| spoken(m, &items))
        .filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))));
    let others = titles_elsewhere(c, url)?;
    let mine = mine.filter(|m| !is_conflict_of(&m.body, &others));
    Ok(wants_a_say(mine.map(|m| m.body.as_str()), url))
}

/// The titles of the pieces of work that the PR at `url` is none of.
fn titles_elsewhere(c: &Core, url: &str) -> Result<Vec<String>, CaptainError> {
    let prs = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let nodes = c.task_nodes()?;
    let above = |id: &String| nodes.get(id)?.task.parent_id.clone();
    let here: BTreeSet<String> = (prs.into_iter().filter(|a| a.ref_ == url))
        .flat_map(|a| std::iter::successors(Some(a.task_id), above))
        .collect();
    let tops = nodes.values().map(|n| &n.task);
    let tops = tops.filter(|t| t.parent_id.is_none());
    let ours: Vec<&str> = (tops.clone().filter(|t| here.contains(&t.id)))
        .map(|t| t.title.as_str())
        .collect();
    let elsewhere = tops.filter(|t| !ours.iter().any(|o| o.contains(&t.title)));
    Ok(elsewhere.map(|t| t.title.clone()).collect())
}

/// Whether the person opened the PR at `url`: to a colleague's nothing goes unasked.
pub(super) async fn is_theirs(url: &str) -> bool {
    let Some(repo) = repo_of(url) else {
        return false;
    };
    let args = ["pr", "list", "--repo", repo, "--state", "open"];
    let more = ["--author", "@me", "--json", "url", "--limit", "200"];
    let found = gh(&[&args[..], &more].concat()).await;
    found.is_ok_and(|o| urls(&o.stdout).contains(url))
}

/// Whether GitHub refused a merge because of a conflict.
fn is_conflict(e: &CaptainError) -> bool {
    let why = e.body.message.to_lowercase();
    e.body.code == ErrorCode::Conflict
        && [
            "not mergeable",
            "cannot be cleanly created",
            "merge conflict",
        ]
        .iter()
        .any(|w| why.contains(w))
}

impl Captain {
    /// Merges the PR of `p`. When a conflict is in the way and the order says to solve it, the order
    /// is kept.
    pub(super) async fn merge_or_keep(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
        own: bool,
    ) -> Result<bool, CaptainError> {
        let e = match merge(&p.url, seen, own).await {
            Err(e) if (given.solves || given.unsaid) && is_conflict(&e) => e,
            done => return done,
        };
        if !given.solves && !own && !is_theirs(&p.url).await {
            return Err(e);
        }
        if self.merge_green.keep(&p.url, given, &p.words) {
            self.rt.bus.emit(&PrMoved);
        }
        Err(e.with_hint(if given.unsaid && own { UNTIL } else { HOLDS }))
    }

    /// Whether `given` covers the solution of a conflict that nobody spoke of.
    pub(super) fn still_unsaid(&self, p: &PrOrder, given: &Given) -> Result<bool, CaptainError> {
        Ok(given.unsaid
            && p.action == Action::Merge
            && !self.store.query(|c| has_a_say(c, &p.url))?)
    }

    /// Whether all that came into the PR after an order that says nothing about conflicts is their
    /// solution. An error while that is not checked and green.
    pub(super) async fn only_solved(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
    ) -> Result<bool, CaptainError> {
        if !given.unsaid || grew(&self.opts.home, &p.url, seen, (given.at, true)).await? {
            return Ok(false);
        }
        // In the person's own PR only what Quoll brought there.
        let own = self.opened(&p.url)?;
        if !own && !went_by_us(&self.opts.home, &seen.head_ref_oid) {
            return Ok(false);
        }
        let of_it = self.store.query(|c| checked_task(c, &p.url, own))?;
        let Some((task, repo, state)) = of_it else {
            return Ok(false);
        };
        let why = match state {
            Checked::Failed => return Ok(false),
            Checked::NotYet => Some("its task is not done and checked"),
            Checked::Passed => {
                self.as_checked(&p.url, &seen.head_ref_oid, (&task, &repo))
                    .await?
            }
        };
        let Some(why) = why else {
            return Ok(true);
        };
        if self.merge_green.keep(&p.url, given, &p.words) {
            self.rt.bus.emit(&PrMoved);
        }
        Err(conflict(format!("not merged yet: {why}")).with_hint(UNTIL))
    }

    /// What the news that a task is done says of its open PRs at `urls` when an order for one waits.
    pub(super) fn solved_to_merge(&self, urls: &[String]) -> Result<String, CaptainError> {
        let now = self.rt.clock.now_ms();
        let mut runs = Vec::new();
        for url in urls.iter().rev() {
            let Some((kept, words)) = self.merge_green.held_up(url, now) else {
                continue;
            };
            let holds =
                |c: &Core| Ok(unopposed(c, &kept, url)? && (kept.solves || !has_a_say(c, url)?));
            if self.store.query(holds)? {
                let words = words.replace('\'', "'\\''");
                runs.push(format!("capi captain pr merge {url} --words '{words}'"));
            }
        }
        if runs.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "\nThe person ordered this merge before the conflict was found, and their words hold. So do not ask and do not list it as waiting for them, whatever else stands here. Once its checks have passed, run:\n{}",
            runs.join("\n")
        ))
    }
}

enum Checked {
    NotYet,
    Failed,
    Passed,
}

/// The task whose PR Quoll opened at `url`, or the last one whose commits went to it when it is not `own`;
/// its repository, and how its own check stands.
fn checked_task(
    c: &Core,
    url: &str,
    own: bool,
) -> Result<Option<(String, String, Checked)>, CaptainError> {
    let prs = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let mut of_it = (prs.into_iter()).filter(|a| a.created_by == "system" && a.ref_ == url);
    let found = if own {
        of_it.next()
    } else {
        of_it.max_by(|a, b| a.created_at.cmp(&b.created_at))
    };
    let Some(pr) = found else {
        return Ok(None);
    };
    if own != is_opened_by_us(c, &pr)? {
        return Ok(None);
    }
    let Some(tree) = c.worktree_for_task(&pr.task_id)? else {
        return Ok(None);
    };
    let last = c.verdict_list(&pr.task_id)?.first().map(|v| v.result);
    let state = if c.task_row(&pr.task_id)?.intent != TaskIntent::Done || pending(c, &pr.task_id)? {
        Checked::NotYet
    } else if last.is_some_and(|r| r != VerdictResult::Pass) {
        Checked::Failed
    } else {
        Checked::Passed
    };
    Ok(Some((pr.task_id, tree.repo, state)))
}

/// Whether the person ordered the merge of the PR at `url` with its conflicts solved, or told Quoll to
/// solve those of this PR, and nothing they wrote since is against it.
pub(in crate::domains) fn is_to_be_solved(
    home: &Path,
    c: &Core,
    url: &str,
    now_ms: i64,
) -> Result<bool, CaptainError> {
    let kept = Green::new(home).kept(url, now_ms);
    let by_words = match kept.filter(|k| k.solves || k.unsaid) {
        Some(kept) => (kept.solves || !has_a_say(c, url)?) && still_ours(c, &kept, url)?,
        None => says_to_solve_it(c, url, now_ms)?,
    };
    Ok(by_words || clicked_to_solve(c, url, now_ms)?)
}

/// Whether they clicked the yes of a card that told them so (`pr_words/to_solve.rs`), which may be newer than a hold.
fn clicked_to_solve(c: &Core, url: &str, now_ms: i64) -> Result<bool, CaptainError> {
    let (_, cards) = since(c)?;
    let yes = |a: &&Ask| {
        let answer = a.answer.as_deref().unwrap_or_default();
        let theirs = a.author == "captain" && a.closed_by.as_deref() == Some("user");
        theirs && is_the_yes_to_solve(&a.body, &a.options, answer, url)
    };
    let newest = (cards.iter().filter(yes)).max_by(|a, b| a.answered_at.cmp(&b.answered_at));
    match newest.and_then(|a| Kept::of_card(a, now_ms)) {
        Some(kept) => still_ours(c, &kept, url),
        None => Ok(false),
    }
}

/// Whether nothing they wrote after `kept` takes it back or keeps Quoll off the PR: "冲突我自己解决" and
/// a click on "另开一个 PR" have no word about merging (exploratory TQ133, 12/26).
fn still_ours(c: &Core, kept: &Kept, url: &str) -> Result<bool, CaptainError> {
    let (items, cards) = since(c)?;
    let off = (said_after(kept, &items, &cards).iter()).any(|said| keeps_off(said, url));
    Ok(!off && unopposed(c, kept, url)?)
}

/// "#6 能合的话给我张卡片，有冲突你直接解决，别再问我" orders no merge yet, and yet they were asked whether the
/// solution may go to #6 (real Claude, 12/26).
fn says_to_solve_it(c: &Core, url: &str, now_ms: i64) -> Result<bool, CaptainError> {
    let (items, _) = since(c)?;
    let newest = (items.iter().rev())
        .filter(|m| spoken(m, &items))
        .find(|m| solves_only(&m.body, url));
    let Some(said) = newest.and_then(|m| Kept::of(m, now_ms)) else {
        return Ok(false);
    };
    // Another repository may have a PR of that number.
    let known = items.iter().any(|m| urls(&m.body).contains(url)) || sees_only(c, url)?;
    Ok(known && still_ours(c, &said, url)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_conflict_keeps_it() {
        let said = |code, why: &str| is_conflict(&CaptainError::new(code, why));
        assert!(said(
            ErrorCode::Conflict,
            "GitHub refused: X Pull request acme/app#14 is not mergeable: the merge commit cannot be cleanly created."
        ));
        assert!(!said(
            ErrorCode::Conflict,
            "GitHub refused: the base branch policy prohibits the merge."
        ));
        assert!(!said(
            ErrorCode::Internal,
            "GitHub could not be reached: not mergeable"
        ));
    }
}
