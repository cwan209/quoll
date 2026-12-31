//! A task that solved the conflicts of the person's own PR ended before its leader had put the commits
//! there: "its own PR" was opened 8 s later, a second one with all of the person's commits in it, and the
//! push was refused, since the task was finished (real Claude, 12/29). "不另开 PR" stood in its text.

use std::path::Path;
use std::sync::PoisonError;

use captain_core::Task;
use captain_protocol::{CaptainError, ErrorCode};

use super::{Stand, WENT, is_named, refuse, speaks_of};
use crate::domains::git::ship::ShipTrees;
use crate::domains::git::worktrees::is_task_branch;
use crate::domains::subscriptions::pr_links::{PrLinks, prs_in};
use crate::run_control::short_id;

impl ShipTrees {
    /// The person's open PR that `task` names and that their words send its commits to: one that its branch
    /// is built on, or that they name in so many words.
    pub(super) async fn built_on(
        &self,
        task: &Task,
        repo_p: &Path,
    ) -> Result<Option<String>, CaptainError> {
        // Most tasks speak of no PR: those cost no look at GitHub.
        let text = format!("{}\n{}", task.title, task.brief);
        if !text.contains('#') && !text.contains("/pull/") {
            return Ok(None);
        }
        let default = self.worktrees.default_branch(repo_p).await;
        let open = self.all_open(repo_p).await?;
        for pr in open.into_iter().filter(|p| speaks_of(task, &p.url)) {
            let theirs = pr.head_ref_name.as_str();
            let is_main = theirs == default || ["main", "master"].contains(&theirs);
            if pr.is_cross_repository || is_task_branch(theirs) || is_main {
                continue;
            }
            let mine = format!("refs/heads/{}", self.worktrees.branch_of(&task.id));
            let there = self.worktrees.fetch_branch(repo_p, theirs).await?;
            // Pushed to since, by them or by another task for the same PR, it is still the PR this one was
            // made for: it got a second one with their commits in it (12/29).
            let goes = if self.stand(repo_p, &mine, &there, &default).await? == Stand::Apart {
                // Its agent never took the PR in. Only their plain words count then.
                is_named(&self.store.query(|c| c.persons_words(&task.id))?, &pr.url)
            } else {
                self.may_go_there(task, repo_p, &pr.url).await?
            };
            if goes {
                return Ok(Some(pr.url));
            }
        }
        Ok(None)
    }

    /// What the agent of the finished `task` hears when Quoll itself puts its commits on the PR at `url` now.
    pub(super) async fn goes_by_itself(
        &self,
        task: &Task,
        repo_p: &Path,
        url: &str,
    ) -> Result<Option<CaptainError>, CaptainError> {
        let sending = (self.in_flight.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&task.id);
        let goes = sending
            && (self.went_to(&task.id)?.as_deref() == Some(url)
                || self.built_on(task, repo_p).await?.as_deref() == Some(url));
        Ok(goes.then(|| {
            refuse(
                ErrorCode::Conflict,
                format!(
                    "{} is finished: Quoll itself puts its commits on {url} now",
                    short_id(&task.id)
                ),
                "nothing is left to do: do not reopen it, and ask nothing",
            )
        }))
    }

    /// Notes that `task`'s commits went to the PR at `url`, for [`super::is_opened_by_us`] and later pushes.
    pub(super) fn attached_there(&self, task: &Task, url: &str) -> Result<(), CaptainError> {
        if self.went_to(&task.id)?.as_deref() == Some(url) {
            return Ok(());
        }
        let links = PrLinks::new(std::sync::Arc::clone(&self.store), None);
        let key = prs_in(url).into_iter().next().map(|(key, _)| key);
        // Attached for another reason before, it has no note yet that says so.
        if !links.attach(&task.id, &key.unwrap_or_default(), url, WENT)?
            && self.went_to(&task.id)?.as_deref() != Some(url)
        {
            self.note(&task.id, format!("PR attached ({WENT}): {url}"))?;
        }
        Ok(())
    }
}
