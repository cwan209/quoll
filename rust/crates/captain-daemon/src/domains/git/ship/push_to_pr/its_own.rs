//! A PR that goes out from a task's own branch. The person had pushed a subtask's branch and opened its PR
//! themselves; the next commits were refused here, as a subtask's work goes into its parent, and the hint led
//! to a command that refused them as well (Luke, 12/31).

use std::path::Path;
use std::sync::{Arc, PoisonError};

use captain_core::{Task, TaskIntent};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::named::is_named;
use super::{Outcome, ask_them, refuse};
use crate::domains::captain::service::lately::written_lately;
use crate::domains::git::cmd::{GhOptions, run_gh};
use crate::domains::git::ship::ShipTrees;
use crate::domains::git::ship::pr_buttons::failed;
use crate::domains::proc::Output;
use crate::domains::subscriptions::pr_links::{PrLinks, prs_in, task_of_branch};
use crate::run_control::short_id;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::domains::git::ship) struct Seen {
    pub state: String,
    pub title: String,
    pub is_draft: bool,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    #[serde(default)]
    is_cross_repository: bool,
}

impl ShipTrees {
    /// Pushes `task`'s commits to the PR at `url` when it goes out from the task's own branch and the person's
    /// words name it. `None`: it goes out from another one.
    pub(super) async fn to_its_own(
        &self,
        task: &Task,
        url: &str,
    ) -> Result<Option<Outcome>, CaptainError> {
        let Some(rec) = self.store.query(|c| c.worktree_for_task(&task.id))? else {
            return Ok(None);
        };
        if !self.goes_out_from(task, url).await {
            return Ok(None);
        }
        // The task's own branch and its own PR: "push it to #9811" in the chat is enough, whenever the task
        // was made.
        let now = self.rt.clock.now_ms();
        let chat = self.store.query(|c| written_lately(c, url, now))?;
        let told = is_named(&chat, url);
        let repo = Path::new(&rec.repo);
        if !told
            && !self.may_go_there(task, repo, url).await?
            && !self.solves_its_own(task, repo, url).await?
        {
            let number = url.rsplit('/').next().unwrap_or_default();
            return Err(refuse(
                ErrorCode::Forbidden,
                format!("nothing the person said for this task names #{number} as a PR to change"),
                ask_them(
                    number,
                    "What an agent wrote does not count",
                    self.in_chinese(task),
                ),
            ));
        }
        let sent = self.push_to_own(task, url).await?;
        Ok(sent.map(|(branch, head_sha, pushed)| Outcome {
            url: url.to_owned(),
            branch,
            head_sha,
            pushed,
        }))
    }

    /// Why no commits of this task go to #`number`, whose `branch` is another task's.
    pub(super) fn of_another(
        &self,
        number: &str,
        branch: &str,
    ) -> Result<CaptainError, CaptainError> {
        let owner = self.store.query(|c| task_of_branch(c, branch))?;
        let hint = owner.map_or_else(
            || "that task is not here: for yours, `capi task pr <task>` opens or updates its PR".to_owned(),
            |id| {
                format!(
                    "work for it goes to that task, {}, whose own commits `capi task push-to-pr {} <url>` puts there; for yours, `capi task pr <task>` opens or updates its PR",
                    short_id(&id),
                    short_id(&id)
                )
            },
        );
        Ok(refuse(
            ErrorCode::Conflict,
            format!("#{number} is the PR of a Quoll task ({branch})"),
            hint,
        ))
    }

    /// Why a subtask's commits do not go to the PR at `url`.
    pub(super) async fn not_a_subtasks(&self, task: &Task, url: &str) -> CaptainError {
        let hand_over = "commit and hand it over: a subtask's work goes into its parent task, whose leader pushes";
        let why = match self.seen(Some(&task.id), url).await {
            Ok(pr) if pr.state != "OPEN" => {
                format!(
                    "{url} is {}: it takes no more commits",
                    pr.state.to_lowercase()
                )
            }
            _ => format!(
                "{} is a subtask: its work goes into its parent task",
                short_id(&task.id)
            ),
        };
        refuse(ErrorCode::Validation, why, hand_over)
    }

    pub(in crate::domains::git::ship) async fn gh_of(
        &self,
        task: Option<&str>,
        args: &[&str],
    ) -> Result<Output, CaptainError> {
        match task {
            Some(id) => self.gh_on(id, args).await,
            None => Ok(Box::pin(run_gh(args, &GhOptions::default())).await),
        }
    }

    pub(in crate::domains::git::ship) async fn seen(
        &self,
        task: Option<&str>,
        url: &str,
    ) -> Result<Seen, CaptainError> {
        let fields = "state,title,isDraft,headRefName,headRefOid,isCrossRepository";
        let out = self
            .gh_of(task, &["pr", "view", url, "--json", fields])
            .await?;
        if out.code != 0 {
            return Err(failed(&out));
        }
        serde_json::from_str(&out.stdout).map_err(|_| {
            CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read")
        })
    }

    /// The task whose own branch the PR goes out from.
    pub(in crate::domains::git::ship) fn owner(
        &self,
        pr: &Seen,
    ) -> Result<Option<Task>, CaptainError> {
        if pr.is_cross_repository {
            return Ok(None);
        }
        let Some(id) = self.store.query(|c| task_of_branch(c, &pr.head_ref_name))? else {
            return Ok(None);
        };
        Ok(self
            .store
            .query(|c| c.task_get(&id))
            .ok()
            .map(|t| t.task.task))
    }

    /// Whether the open PR at `url` goes out from `task`'s own branch. Not known, it is not.
    async fn goes_out_from(&self, task: &Task, url: &str) -> bool {
        let Ok(seen) = self.seen(Some(&task.id), url).await else {
            return false;
        };
        let owner = self.owner(&seen).ok().flatten();
        seen.state == "OPEN" && owner.is_some_and(|t| t.id == task.id)
    }

    /// Pushes `task`'s branch to the open PR at `url` when that PR goes out from it: a subtask's too, whose
    /// work otherwise goes into its parent only. `None`: it goes out from another branch.
    async fn push_to_own(
        &self,
        task: &Task,
        url: &str,
    ) -> Result<Option<(String, String, bool)>, CaptainError> {
        let Some((key, _)) = prs_in(url).into_iter().next() else {
            return Ok(None);
        };
        let seen = self.seen(Some(&task.id), url).await?;
        if seen.state != "OPEN" || self.owner(&seen)?.is_none_or(|t| t.id != task.id) {
            return Ok(None);
        }
        let (sha, pushed) = self.bring_up(task, (&key, url), &seen, false).await?;
        Ok(Some((seen.head_ref_name, sha, pushed)))
    }

    /// The commit the PR is at once it has all that `task`'s branch has, and whether that took a push.
    /// `finished`: nothing goes out while the task is still being worked on.
    pub(in crate::domains::git::ship) async fn bring_up(
        &self,
        task: &Task,
        (key, url): (&str, &str),
        pr: &Seen,
        finished: bool,
    ) -> Result<(String, bool), CaptainError> {
        // Quoll may be sending it out itself right now.
        self.settled(&task.id).await;
        let task = self.store.query(|c| c.task_get(&task.id))?.task.task;
        let nothing = (pr.head_ref_oid.clone(), false);
        let id = short_id(&task.id);
        if finished && task.intent == TaskIntent::Todo && task.archived_at.is_none() {
            return Err(not_done(&id));
        }
        let rec = self.store.query(|c| c.worktree_for_task(&task.id))?;
        let Some(rec) = rec.filter(|_| task.intent != TaskIntent::Cancelled) else {
            return Ok(nothing);
        };
        let (repo, branch) = (Path::new(&rec.repo), pr.head_ref_name.as_str());
        if !repo.is_dir() || !self.worktrees.branch_exists(repo, branch).await {
            return Ok(nothing);
        }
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
        let out = self.put_there(&task, repo, (url, pr), finished).await;
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&task.id);
        let out = out?;
        // Its own branch, so its own PR, as the next look at GitHub would find as well.
        PrLinks::new(Arc::clone(&self.store), None).attach(
            &task.id,
            key,
            url,
            &format!("its branch {branch}"),
        )?;
        Ok(out)
    }

    async fn put_there(
        &self,
        task: &Task,
        repo: &Path,
        (url, pr): (&str, &Seen),
        finished: bool,
    ) -> Result<(String, bool), CaptainError> {
        let done = task.intent == TaskIntent::Done;
        self.all_on_branch(task, done).await?;
        let branch = pr.head_ref_name.as_str();
        let (mine, there) = self.ends(repo, branch).await?;
        // A branch of the same name in another repository, or somebody pushed this second.
        if there != pr.head_ref_oid {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                format!("{url} is not where {branch} is on origin: nothing was pushed"),
            )
            .with_hint("somebody may be pushing right now: run it again in a minute"));
        }
        if self.worktrees.is_ancestor(repo, &mine, &there).await {
            return Ok((there, false));
        }
        if finished && !done && task.archived_at.is_some() {
            return Err(put_away(&short_id(&task.id)));
        }
        if finished && !done {
            return Err(not_done(&short_id(&task.id)));
        }
        let default = self.worktrees.default_branch(repo).await;
        let number = url.rsplit('/').next().unwrap_or_default();
        let to = (branch, default.as_str(), number);
        if let Some(files) = self.push_onto(task, repo, branch, to).await? {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                format!(
                    "Somebody pushed to {branch} meanwhile, and it conflicts in {}: nothing was pushed",
                    files.join(", ")
                ),
            )
            .with_hint("reopen the task to have its agent solve that, then run this again. No need to ask the person"));
        }
        let now = self.ends(repo, branch).await?.1;
        let pushed = now != there;
        Ok((now, pushed))
    }

    /// Where `branch` is here and on origin.
    async fn ends(&self, repo: &Path, branch: &str) -> Result<(String, String), CaptainError> {
        let theirs = self.worktrees.fetch_branch(repo, branch).await?;
        let mine = self
            .commit_at(repo, &format!("refs/heads/{branch}"))
            .await?;
        Ok((mine, self.commit_at(repo, &theirs).await?))
    }
}

/// Nobody goes on with an archived task, so "once it is done" would be a promise that nothing keeps.
fn put_away(id: &str) -> CaptainError {
    CaptainError::new(
        ErrorCode::Conflict,
        format!("Not sent out: {id} was archived before its new commits were checked"),
    )
    .with_hint(format!(
        "nobody goes on with it, so do not say that it goes out later. Say that these commits were never checked and ask whether to finish the task first: on their yes `capi task unarchive {id}`, and run this again with the same words once it is done"
    ))
}

fn not_done(id: &str) -> CaptainError {
    CaptainError::new(
        ErrorCode::Conflict,
        format!("Not sent out yet: {id} is still being worked on or checked"),
    )
    .with_hint("their words hold for a day: say in one line that it goes out once that is done, and run this again with the same words when you hear so. No card")
}
