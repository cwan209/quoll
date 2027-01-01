//! "做完不用问我，直接合并", kept for a task before it had a PR (`pr_promised.rs`; Luke 12/25: it holds for
//! that task only). Here: whether the PR is what they meant: done and checked, GitHub's checks green, no conflict, and no commit in it that
//! the check did not see. Where any of it is in doubt, a card asks as always.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::domains::wiki::{Artifact, ArtifactListParams};
use captain_core::{Ask, AskListParams, AskState, Core, Task, TaskIntent, TaskNode, VerdictResult};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::Captain;
use super::pr::{conflict, gh, spoken, squeezed};
use super::pr_list::LOOK_BACK;
use super::pr_promised::Kept;
use super::pr_when_ready::HOLDS;
use crate::domains::git::ship::recheck::pending;
use crate::domains::sources::pr_checks::{has_checks, is_over};
use crate::domains::text::clip;

/// How many of their later messages the agent is shown, and how much of each.
const SINCE: usize = 8;
const SINCE_CHARS: usize = 200;

/// Such words, and the task whose PR they are for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Standing {
    /// The message that says it.
    pub message: String,
    pub words: String,
    /// What they wrote since: no list of words knows every way to say "not yet".
    since: Vec<String>,
    /// The task that has the PR, and the top one it belongs to.
    task: String,
    pub root: String,
}

/// How the task of such words stands.
pub(super) struct AtCheck {
    pub done: bool,
    passed: bool,
    /// Something was merged into its PR since the check.
    pub unchecked: bool,
    pub repo: Option<String>,
}

pub(super) fn at_check(c: &Core, s: &Standing) -> Result<AtCheck, CaptainError> {
    let last = |id: &str| -> Result<Option<VerdictResult>, CaptainError> {
        Ok(c.verdict_list(id)?.first().map(|v| v.result))
    };
    let is_done = |id: &str| -> Result<bool, CaptainError> {
        Ok(c.task_get(id)?.task.task.intent == TaskIntent::Done)
    };
    let of = [last(&s.task)?, last(&s.root)?];
    let pass = Some(VerdictResult::Pass);
    Ok(AtCheck {
        done: is_done(&s.root)? && is_done(&s.task)?,
        passed: of.contains(&pass) && of.iter().all(|v| v.is_none() || *v == pass),
        unchecked: pending(c, &s.root)?,
        repo: c.worktree_for_task(&s.task)?.map(|w| w.repo),
    })
}

/// Quoll's cards that the person answered.
pub(super) fn answered(c: &Core) -> Result<Vec<Ask>, CaptainError> {
    c.ask_all(&AskListParams {
        state: Some(AskState::Answered),
        route_to: Some("user".into()),
        ..AskListParams::default()
    })
}

pub(super) fn root_of<'a>(nodes: &'a BTreeMap<&str, &TaskNode>, id: &str) -> Option<&'a Task> {
    let mut at = &nodes.get(id)?.task;
    // A loop in bad data must end.
    for _ in 0..64 {
        let Some(up) = &at.parent_id else {
            return Some(at);
        };
        at = &nodes.get(up.as_str())?.task;
    }
    None
}

/// Whether the PR at `url` is for something they asked for later, added to the same top task: it was
/// begun when another PR of that task already stood. "做完直接合" was not said of it, yet the news told
/// the chat agent to merge it (real Claude, 12/26). `tree` has the PRs of the top task, `begun` is
/// when the task of this one was made.
fn is_later_wish(tree: &[Artifact], url: &str, begun: &str) -> bool {
    let ours = || tree.iter().filter(|a| a.created_by == "system");
    let Some(this) = ours().find(|a| a.ref_ == url) else {
        return false;
    };
    ours().filter(|a| a.ref_ != url).any(|a| {
        let since = if a.task_id == this.task_id {
            &this.created_at
        } else {
            begun
        };
        a.created_at.as_str() < since
    })
}

/// What was promised about the PR at `url`, which Quoll opened for a task.
pub(super) fn standing(
    c: &Core,
    url: &str,
    promised: &HashMap<String, Kept>,
) -> Result<Option<Standing>, CaptainError> {
    if promised.is_empty() {
        return Ok(None);
    }
    let prs = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let of_it: BTreeSet<&str> = (prs.iter())
        .filter(|a| a.created_by == "system" && a.ref_ == url)
        .map(|a| a.task_id.as_str())
        .collect();
    let [task] = of_it.into_iter().collect::<Vec<_>>()[..] else {
        return Ok(None);
    };
    let all = c.task_nodes()?;
    let nodes: BTreeMap<&str, &TaskNode> = all.values().map(|n| (n.task.id.as_str(), n)).collect();
    let Some(root) = root_of(&nodes, task) else {
        return Ok(None);
    };
    let Some(kept) = promised.get(&root.id).filter(|k| !k.off) else {
        return Ok(None);
    };
    let tree = c.artifact_list(&ArtifactListParams {
        root_id: Some(root.id.clone()),
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let begun = nodes.get(task).map(|n| n.task.created_at.as_str());
    if is_later_wish(&tree, url, begun.unwrap_or_default()) {
        return Ok(None);
    }
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    // What they said since is not all there to look at.
    let whole = i64::try_from(page.items.len()).is_ok_and(|n| n < LOOK_BACK);
    if !whole && page.items.first().is_some_and(|m| m.created_at > kept.at) {
        return Ok(None);
    }
    let since = (page.items.iter())
        .filter(|m| m.created_at > kept.at && spoken(m, &page.items))
        .map(|m| m.body.clone())
        .collect();
    Ok(Some(Standing {
        message: kept.source.clone(),
        words: kept.words.clone(),
        since,
        task: task.to_owned(),
        root: root.id.clone(),
    }))
}

/// Their newest words since the order, a line each, for the agent to judge: a card when they hold it up.
pub(super) fn but_read(since: &str) -> String {
    if since.is_empty() {
        return String::new();
    }
    format!(
        "\nBut read what they wrote since. When any of it, in whatever words, wants this looked at first, held, merged by themselves or not merged, do not merge: ask on a card.\n{since}\n"
    )
}

fn since(words: &[String]) -> String {
    let newest = words.iter().rev().take(SINCE).rev();
    let lines: Vec<String> = newest
        .map(|w| format!("- {}", clip(&squeezed(w), SINCE_CHARS)))
        .collect();
    but_read(&lines.join("\n"))
}

/// GitHub's word on one check: of its own kind, or a commit status.
#[derive(Debug, Deserialize)]
struct Check {
    conclusion: Option<String>,
    state: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Now {
    head_ref_oid: String,
    #[serde(default)]
    mergeable: String,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    status_check_rollup: Option<Vec<Check>>,
    #[serde(default)]
    is_draft: bool,
}

/// Why the PR is not to be merged yet as GitHub has it. `ci`: its repository has checks. Those may be
/// for what is on main only, or for PRs that are no draft: a draft without any waited for them for
/// good (exploratory test, 1/1). `pr_undraft.rs` looks for them once it is none.
fn not_yet(now: &Now, ci: bool) -> Option<&'static str> {
    let checks = now.status_check_rollup.as_deref().unwrap_or_default();
    let word = |c: &Check| {
        let said = c.conclusion.as_deref().filter(|w| !w.is_empty());
        said.or(c.state.as_deref()).unwrap_or_default().to_owned()
    };
    let is = |c: &Check, words: &[&str]| words.contains(&word(c).as_str());
    let good = |c: &Check| is(c, &["SUCCESS", "NEUTRAL", "SKIPPED"]);
    if now.mergeable == "CONFLICTING" {
        Some(
            "it has conflicts, which its task's agent solves without a word from you, so make no task for that",
        )
    } else if now.review_decision.as_deref() == Some("CHANGES_REQUESTED") {
        Some("a reviewer asked for changes")
    } else if now.review_decision.as_deref() == Some("REVIEW_REQUIRED") {
        Some("a colleague has to approve it first")
    } else if checks.iter().any(|c| is(c, &["", "PENDING", "EXPECTED"]))
        || (ci && checks.is_empty() && !now.is_draft)
    {
        Some("its checks still run")
    } else if !checks.iter().all(good) {
        Some("its checks failed")
    } else {
        None
    }
}

impl Captain {
    /// The person's words that ask to merge the PR at `url` when its task is done.
    pub(super) fn when_done(&self, url: &str) -> Result<Option<Standing>, CaptainError> {
        let promised = self.merge_promises.all();
        self.store.query(|c| standing(c, url, &promised))
    }

    /// Refuses to merge the PR at `url` for such words until its task is done and checked, and
    /// GitHub has nothing against it.
    pub(super) async fn ready_for(
        &self,
        s: &Standing,
        url: &str,
        head: &str,
    ) -> Result<(), CaptainError> {
        let wait = |why: &str| {
            self.merge_later(url, &s.root);
            Err(conflict(format!("not merged yet: {why}. {HOLDS}")))
        };
        let AtCheck {
            done,
            passed,
            unchecked,
            repo,
        } = self.store.query(|c| at_check(c, s))?;
        if !done || unchecked {
            return wait("its task is not done and checked");
        }
        let (Some(repo), true) = (repo, passed) else {
            return Err(CaptainError::new(
                ErrorCode::Forbidden,
                "Not done: the task did not pass its check, and the person's words are for one that did. Ask them on a card, and when they say yes run this again with --anyway",
            ));
        };
        match self.as_checked(url, head, (&s.task, &repo)).await? {
            Some(why) => wait(why),
            None => Ok(()),
        }
    }

    /// Why the PR at `url`, of a finished `task` in `repo`, is not to be merged yet. An error when it
    /// is not at the commit that was checked.
    pub(super) async fn as_checked(
        &self,
        url: &str,
        head: &str,
        (task, repo): (&str, &str),
    ) -> Result<Option<&'static str>, CaptainError> {
        let fields = "headRefOid,mergeable,reviewDecision,statusCheckRollup,isDraft";
        let out = gh(&["pr", "view", url, "--json", fields]).await?;
        let now: Now = serde_json::from_str(&out.stdout).map_err(|_| {
            CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read")
        })?;
        if let Some(why) = not_yet(&now, has_checks(Path::new(repo))) {
            return Ok(Some(why));
        }
        let worktrees = self.done_news.worktrees();
        let ours = match worktrees {
            Some(w) => w.is_tip(Path::new(repo), task, &now.head_ref_oid).await,
            None => false,
        };
        if !ours || now.head_ref_oid != head {
            return Err(CaptainError::new(
                ErrorCode::Forbidden,
                "Not done: the PR is at another commit than the one that was checked. Ask the person on a card, and when they say yes run this again with --anyway",
            ));
        }
        Ok(None)
    }

    /// What the news that a finished task is done also says, when its PRs are to be merged now.
    pub(super) fn to_merge(&self, task_id: &str) -> Result<String, CaptainError> {
        let promised = self.merge_promises.all();
        let mut left = Vec::new();
        let found = self.store.query(|c| {
            if c.task_get(task_id)?.task.task.parent_id.is_some() {
                return Ok(Vec::new());
            }
            let prs = c.artifact_list(&ArtifactListParams {
                root_id: Some(task_id.to_owned()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            let mut found = Vec::new();
            for a in prs.iter().filter(|a| a.created_by == "system") {
                // Merged already: said again when a later wish was done, it read as an order for the
                // PR of that one (real Claude, 12/26).
                if is_over(c, &a.ref_)? {
                    continue;
                }
                left.push(a.ref_.clone());
                found.extend(standing(c, &a.ref_, &promised)?.map(|s| (a.ref_.clone(), s)));
            }
            Ok(found)
        })?;
        let Some((_, said)) = found.first() else {
            return self.solved_to_merge(&left);
        };
        let since = since(&said.since);
        let words = said.words.replace('\'', "'\\''");
        let runs: Vec<String> = (found.iter().rev())
            .map(|(url, _)| format!("capi captain pr merge {url} --words '{words}'"))
            .collect();
        Ok(format!(
            "\nThe person said to merge it when it is done, without asking them. So do not ask and do not list it as waiting for them, whatever else stands here.{since} Once its checks have passed, run:\n{}",
            runs.join("\n")
        ))
    }
}

#[cfg(test)]
#[path = "pr_when_done_tests.rs"]
mod tests;
