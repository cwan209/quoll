//! `task.openPr` (Luke 12/22: "Worker should be able to raise PR"): a worker opens the PR of its own
//! top-level task before the task is verified, when its brief asks for one. The person does it too, and
//! so does the chat agent on their word (Luke 12/28): theirs also sends out finished work that stayed on
//! its branch.
//!
//! The daemon does it rather than the worker's `gh`: inside the sandbox `gh` cannot reach macOS's
//! certificate service (trustd), so every call fails with a TLS error, and outside it each call is
//! a card. Here the limits are code, not a prompt: this branch only, against the default branch,
//! never forced, a draft unless config.json says otherwise, one open PR per branch.

use std::path::Path;
use std::sync::PoisonError;

use captain_core::{Task, TaskIntent};
use captain_protocol::{CaptainError, ErrorCode, Role};
use serde::{Deserialize, Serialize};

use super::pr_refresh::{By, signed};
use super::{NewPr, ShipTrees, is_offline};
use crate::domains::captain::service::push_second_look::{Going, PUSH};
use crate::domains::captain::service::push_told::{UNCLEAR, not_told_to_push};
use crate::domains::git::land::has_no_origin;
use crate::domains::git::worktrees::pre_push;
use crate::domains::git::worktrees::{OnBranch, Remote};
use crate::domains::subscriptions::pr_links::{PrLinks, prs_in, record_pr};
use crate::domains::workspace_config::{self, PullRequestMode};
use crate::run_control::short_id;

#[derive(Debug, Deserialize)]
pub struct Params {
    pub id: String,
    pub title: Option<String>,
    pub body: Option<String>,
    /// The person's words that ask for it, from the chat agent (1.98).
    pub words: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Opened {
    pub url: String,
    pub created: bool,
    pub branch: String,
    pub base: String,
}

pub(super) fn refuse(message: impl Into<String>, hint: &str) -> CaptainError {
    CaptainError::new(ErrorCode::Validation, message).with_hint(hint)
}

/// What a worker can do about a push that failed: nothing, when only the network was away.
pub(super) fn push_hint(why: &str) -> &'static str {
    if why.contains(pre_push::REFUSED) {
        "the repository decides what may be pushed: mend what its hook names, never go round it. When only a person can allow it, ask them (`capi ask create`) with the hook's words"
    } else if is_offline(why) {
        "the network was away, which is not yours to fix and no reason to stop or ask: commit and hand the task over; Quoll pushes the branch and opens the PR itself once the task passes"
    } else {
        "if origin has commits you lack, `git fetch origin` and merge them; never force"
    }
}

/// How the chat agent asks when nothing the person said counts.
fn ask_first(task: &Task) -> String {
    format!(
        "ask them on a card: `capi ask create \"Push \\\"{}\\\" and open its draft PR?\" --route-to user --options \"Push it\" --options \"Leave it\"` (in their language, with the task's title), then run this again with their answer as --words. It always opens a draft PR with the push. Never give them the command to run",
        task.title
    )
}

impl ShipTrees {
    /// The permission rule already holds a worker to its own task, and a trial variant may not
    /// change its task at all (`dispatch.rs`).
    pub async fn open_when_asked(&self, by: Role, p: &Params) -> Result<Opened, CaptainError> {
        let task = self.store.query(|c| c.task_get(&p.id))?.task.task;
        if by == Role::Captain
            && let Some(why) = self.why_not_told(&task, p).await?
        {
            return Err(
                CaptainError::new(ErrorCode::Forbidden, format!("Not pushed: {why}"))
                    .with_hint(ask_first(&task)),
            );
        }
        // Quoll may be at this task itself, just finished: sending it out, or only looking whether to
        // offer that. Their words then were turned away as "the PR is being opened", when none was.
        self.settled(&task.id).await;
        let task = self.store.query(|c| c.task_get(&p.id))?.task.task;
        let worker = by == Role::Worker;
        if task.parent_id.is_some() && !self.worktrees.is_pr_unit(&task)? {
            return Err(refuse(
                format!(
                    "{} is a subtask: it has no PR of its own",
                    short_id(&task.id)
                ),
                "commit and hand it over; its work is merged into its parent task, and the top-level task gets the PR",
            ));
        }
        let done = task.intent == TaskIntent::Done;
        if task.intent == TaskIntent::Cancelled || (done && worker) {
            return Err(refuse(
                format!("{} is finished", short_id(&task.id)),
                "Quoll opens a finished task's PR itself; reopen the task to change it",
            ));
        }
        let Some(rec) = self.store.query(|c| c.worktree_for_task(&task.id))? else {
            return Err(refuse(
                format!("{} has no branch", short_id(&task.id)),
                "only a task that ran in a repository has one",
            ));
        };
        let fresh = self
            .in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(task.id.clone());
        if !fresh {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                "Quoll is still busy with this task's work",
            )
            .with_hint("nothing was pushed by this call: run it again in a minute"));
        }
        let out = match self.all_on_branch(&task, done).await {
            Ok(()) => self.open_now(&task, Path::new(&rec.repo), p, worker).await,
            Err(e) => Err(e),
        };
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&task.id);
        if out.is_ok() {
            self.waits.sent_by_hand(&task.id, std::time::Instant::now());
        }
        out
    }

    /// Why the person's words do not send `task` out.
    async fn why_not_told(
        &self,
        task: &Task,
        p: &Params,
    ) -> Result<Option<&'static str>, CaptainError> {
        let words = p.words.as_deref().unwrap_or_default();
        let look = |read: Option<&str>| {
            let now = self.rt.clock.now_ms();
            (self.store).query(|c| not_told_to_push(c, task, words, now, read))
        };
        let no = look(None)?;
        if no != Some(UNCLEAR) {
            return Ok(no);
        }
        let nodes = self.store.query(captain_core::Core::task_nodes)?;
        let mut others: Vec<&Task> = (nodes.values().map(|n| &n.task))
            .filter(|t| t.id != task.id && t.parent_id.is_none() && t.archived_at.is_none())
            .collect();
        others.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        let going = Going {
            rules: &PUSH,
            what: format!("push the task \"{}\" and open its draft PR", task.title),
            others: others.into_iter().map(|t| t.title.clone()).collect(),
        };
        let read = self.push_read.order(&self.rt, &self.store, &going).await;
        // Anew: they may have written meanwhile.
        read.map_or(Ok(no), |quote| look(Some(&quote)))
    }

    /// A finished task's branch gets the work of its subtasks and what was committed beside it first, as
    /// it does before Quoll sends it out by itself.
    pub(super) async fn all_on_branch(&self, task: &Task, done: bool) -> Result<(), CaptainError> {
        if !done {
            return Ok(());
        }
        self.worktrees.bring_in(&task.id).await?;
        match self.worktrees.settle_branch(&task.id).await? {
            OnBranch::Stray(why) => Err(CaptainError::new(
                ErrorCode::Conflict,
                format!("Not pushed: {why}"),
            )
            .with_hint("reopen the task and have that work put on its branch")),
            _ => Ok(()),
        }
    }

    async fn open_now(
        &self,
        task: &Task,
        repo_p: &Path,
        p: &Params,
        worker: bool,
    ) -> Result<Opened, CaptainError> {
        let branch = self.worktrees.branch_of(&task.id);
        if let Remote::Unclear(names) = self.worktrees.remote(repo_p).await? {
            return Err(refuse(
                format!(
                    "this repository has several remotes ({}) and none is called origin, so nothing says where the PR goes",
                    names.join(", ")
                ),
                "commit and hand the task over: Quoll asks the person once it passes",
            ));
        }
        if has_no_origin(&self.worktrees, repo_p).await? {
            return Err(refuse(
                "this repository has no origin, so there is nowhere to open a PR",
                "commit and hand the task over: Quoll lands it on the default branch once it passes",
            ));
        }
        let on = self.base_of(task, repo_p).await?;
        let (stack, base) = (on.note(), on.branch.as_str());
        if !self.has_commits(repo_p, &branch, base).await? {
            return Err(refuse(
                format!("{branch} has no commits beyond {base}"),
                "commit your work first",
            ));
        }
        self.push_branch(repo_p, &branch).await.map_err(|why| {
            let hint = push_hint(&why);
            CaptainError::new(ErrorCode::Conflict, why).with_hint(hint)
        })?;
        // Open ones only: a merged or closed PR does not carry the new commits anywhere.
        let known = self.pr_of(repo_p, &branch, "open").await?;
        let created = known.is_none();
        // `off` stops the PR nobody asked for; this one was asked for, so it is a draft then too.
        let draft = workspace_config::load(&self.rt.config.home)
            .git
            .pull_request
            .unwrap_or_default()
            != PullRequestMode::Ready;
        let url = if let Some(url) = known {
            if p.title.is_some() || p.body.is_some() {
                let hook = self.skipped_hook(repo_p).await;
                let body = p.body.as_ref();
                let body = body.map(|b| format!("{stack}{b}{}", hook.in_pr()));
                self.worker_rewords(task, repo_p, &url, p.title.as_deref(), body.as_deref())
                    .await;
            }
            url
        } else {
            let text = self.pr_text(task, repo_p, &branch, &on).await?;
            let hook = self.skipped_hook(repo_p).await;
            let body = p.body.as_ref().unwrap_or(&text.body);
            let body = format!("{stack}{body}{}", hook.in_pr());
            let title = p.title.as_deref().unwrap_or(&text.title);
            let by = if p.body.is_some() || p.title.is_some() {
                By::Worker
            } else {
                By::Captain
            };
            let new = NewPr {
                branch: &branch,
                base,
                title,
                body: &signed(by, title, &body),
                draft,
            };
            self.create_pr(repo_p, &new).await.map_err(|why| {
                CaptainError::new(
                    ErrorCode::Internal,
                    format!("Pushed {branch}, but gh could not open a PR: {why}"),
                )
                .with_hint("this ran outside your sandbox with the person's gh login: do not retry it with gh, ask the person if the reason is not yours to fix")
            })?
        };
        let why = match (created, worker, draft) {
            (true, true, true) => "opened by its worker, draft",
            (true, true, false) => "opened by its worker",
            (true, false, true) => "opened as the person asked, draft",
            (true, false, false) => "opened as the person asked",
            (false, _, _) => "already open for its branch",
        };
        // Attached like any PR of the task: shown on it, and its CI and reviews wake the worker.
        if let Some((key, url)) = prs_in(&url).into_iter().next() {
            let links = PrLinks::new(std::sync::Arc::clone(&self.store), None);
            // Archived or cancelled while the hooks of the push ran, the task had a PR that it did
            // not show (exploratory test, 1/1).
            if !links.attach(&task.id, &key, &url, why)? && created {
                self.note(&task.id, format!("PR attached ({why}): {url}"))?;
                record_pr(&self.store, &task.id, &url);
            }
        }
        tracing::info!(task = task.id, url, created, worker, "PR opened when asked");
        Ok(Opened {
            url,
            created,
            branch,
            base: base.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_hands_over_when_only_the_network_is_away() {
        let offline = push_hint("Could not push x to origin: Could not resolve host: github.com");
        assert!(offline.contains("hand the task over"), "{offline}");
        let behind = push_hint("Could not push x to origin: ! [rejected] x -> x (fetch first)");
        assert!(behind.contains("git fetch origin"), "{behind}");
    }
}
