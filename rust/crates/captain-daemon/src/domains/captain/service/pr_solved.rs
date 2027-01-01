//! "合了吧，有冲突你解决", from the merge that GitHub refused until the conflict is solved. The words
//! allow both steps after that: the task's commits go to the PR, and the PR is merged. Each took one
//! more click, though a card had said "不再问你" (real Claude, 12/26).

use std::path::Path;

use captain_protocol::{CaptainError, ErrorCode};

use super::Captain;
use super::pr::{Given, PrOrder, Seen, gh, merge};
use super::pr_green::Green;
use super::pr_when_done::but_read;
use crate::domains::captain::pr_words::urls;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::pr_rule::Rule;
use crate::domains::sources::pace::PrMoved;

/// What the chat agent does while the order is kept.
/// "#185 的分支含最新的 main" stood in the task: each merge of another PR meant one more push there and its checks anew,
/// 4 pushes and 11 min; and words that main had got meanwhile were asked about, two of two (real Claude, 12/29).
const HOLDS: &str = "Unless they wanted to be asked about conflicts, the person's words hold until this PR is merged: no card, neither for the commits nor for the merge. Have the conflict solved in a task of its own whose commits go to this PR (`capi task push-to-pr`; no `--parent`, a subtask cannot push), and once they are there and the checks have passed run this again with the same --words. Say in the task: it is done once GitHub shows no conflict, not once the branch has the newest main, so main is merged in again only when it conflicts again; and what main has got meanwhile stays as it is there, without a question";

/// The same for a PR of Quoll's own.
const UNTIL: &str = "Unless they wanted to be asked about conflicts, the person's words hold until this PR is merged: ask nothing about the conflict, on no card. Quoll sees to it in the PR's own task. Once that task is done and the checks have passed, run this again with the same --words";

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
        && Rule::of(e).is_none()
        && [
            "not mergeable",
            "cannot be cleanly created",
            "merge conflict",
        ]
        .iter()
        .any(|w| why.contains(w))
}

impl Captain {
    /// Merges the PR of `p`. When a conflict is in the way of one that Quoll or the person opened, the order is
    /// kept until that is solved (Luke, 12/28: "直接合").
    pub(super) async fn merge_or_keep(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
        own: bool,
    ) -> Result<bool, CaptainError> {
        let e = match merge(&p.url, seen, own).await {
            Err(e) if is_conflict(&e) => e,
            Err(e) => return Err(Box::pin(self.by_the_rules(p, given, seen, own, e)).await),
            done => return done,
        };
        if !own && !is_theirs(&p.url).await {
            return Err(e);
        }
        if self.merge_green.keep(&p.url, given, &p.words, true) {
            self.rt.bus.emit(&PrMoved);
        }
        Err(e.with_hint(if own { UNTIL } else { HOLDS }))
    }

    /// What the news that a task is done says of its open PRs at `urls` when an order for one waits.
    pub(super) fn solved_to_merge(&self, urls: &[String]) -> Result<String, CaptainError> {
        let now = self.rt.clock.now_ms();
        let (mut runs, mut read) = (Vec::new(), String::new());
        for url in urls.iter().rev() {
            let held = self
                .store
                .query(|c| self.merge_green.held_up(c, url, now))?;
            let Some((words, since)) = held else {
                continue;
            };
            let words = words.replace('\'', "'\\''");
            runs.push(format!("capi captain pr merge {url} --words '{words}'"));
            if since.len() > read.len() {
                read = since;
            }
        }
        if runs.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "\nThe person ordered this merge before the conflict was found, and their words hold. So do not ask and do not list it as waiting for them, whatever else stands here.{} Once its checks have passed, run:\n{}",
            but_read(&read),
            runs.join("\n")
        ))
    }
}

/// Whether the person ordered the merge of the PR at `url` and it waits: a commit that only solves its
/// conflicts goes there then.
pub(in crate::domains) fn is_to_be_solved(home: &Path, url: &str, now_ms: i64) -> bool {
    Green::new(home).kept(url, now_ms).is_some()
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
            "GitHub refused: X Pull request acme/app#14 is not mergeable: the base branch policy prohibits the merge."
        ));
        assert!(!said(
            ErrorCode::Internal,
            "GitHub could not be reached: not mergeable"
        ));
    }
}
