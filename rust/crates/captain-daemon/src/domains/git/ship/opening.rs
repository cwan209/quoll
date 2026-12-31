//! Pushes a task's branch and opens its PR.

use std::path::Path;
use std::sync::LazyLock;

use captain_core::Task;
use captain_core::domains::tasks::lands_alone;
use captain_protocol::CaptainError;
use regex::Regex;

use super::again::Past;
use super::other_branch::ALL_ITS_OWN;
use super::pr_refresh::{By, signed};
use super::units::Base;
use super::{ShipTrees, elsewhere, gh_read};
use crate::domains::git::cmd::{GhOptions, run_gh};
use crate::domains::sources::pace::PrMoved;
use crate::domains::subscriptions::pr_links::record_pr;
use crate::domains::workspace_config::PullRequestMode;

static PR_URL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"https://github\.com/[\w.-]+/[\w.-]+/pull/\d+").ok());

pub(super) fn pr_url(text: &str) -> Option<String> {
    PR_URL
        .as_ref()
        .and_then(|r| r.find(text))
        .map(|m| m.as_str().to_owned())
}

/// GitHub's word for a PR against a branch that it does not have.
const BASE_GONE: &str = "Base ref must be a branch";

pub(super) struct NewPr<'a> {
    pub(super) branch: &'a str,
    pub(super) base: &'a str,
    pub(super) title: &'a str,
    pub(super) body: &'a str,
    pub(super) draft: bool,
}

impl ShipTrees {
    /// Never forced: commits on origin that the branch lacks make it fail, with git's reason.
    pub(super) async fn push_branch(&self, repo_p: &Path, branch: &str) -> Result<(), String> {
        self.push_while(repo_p, branch, &|| true).await
    }

    /// The same, unless nobody wants it any more once the repository's hook has run.
    pub(super) async fn push_while(
        &self,
        repo_p: &Path,
        branch: &str,
        wanted: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<(), String> {
        self.upload_lfs(repo_p, branch).await?;
        let pushed = self.worktrees.push_while(repo_p, branch, wanted).await;
        if pushed.code == 0 {
            self.rt.bus.emit(&PrMoved);
            return Ok(());
        }
        Err(format!(
            "Could not push {branch} to origin: {}",
            pushed.stderr.trim()
        ))
    }

    /// The newest PR from `branch` in `state` (gh's `--state`).
    pub(super) async fn pr_of(
        &self,
        repo_p: &Path,
        branch: &str,
        state: &str,
    ) -> Result<Option<String>, CaptainError> {
        let args = [
            "pr", "list", "--head", branch, "--state", state, "--json", "url", "--limit", "1",
        ];
        let found = gh_read::ask(&args, &self.gh(repo_p).await).await?;
        Ok(found.as_deref().and_then(pr_url))
    }

    pub(super) async fn gh<'a>(&self, repo_p: &'a Path) -> GhOptions<'a> {
        GhOptions {
            cwd: Some(repo_p),
            git_pin: self.worktrees.git_options(repo_p).pin,
            repo: self.worktrees.gh_repo(repo_p).await,
            ..GhOptions::default()
        }
    }

    pub(super) async fn create_pr(&self, repo_p: &Path, pr: &NewPr<'_>) -> Result<String, String> {
        let mut args = vec![
            "pr", "create", "--head", pr.branch, "--base", pr.base, "--title", pr.title, "--body",
            pr.body,
        ];
        if pr.draft {
            args.push("--draft");
        }
        let created = Box::pin(run_gh(&args, &self.gh(repo_p).await)).await;
        (created.code == 0)
            .then(|| pr_url(&created.stdout))
            .flatten()
            .ok_or_else(|| created.stderr.trim().to_owned())
    }

    pub(super) async fn open_pr(
        &self,
        task: &Task,
        repo_p: &Path,
        branch: &str,
        base: &Base,
        mode: PullRequestMode,
    ) -> Result<Option<String>, CaptainError> {
        match self.past_pr(task, repo_p, branch, &base.branch).await? {
            Past::Has { url, note, goes_to } => {
                self.note(&task.id, note)?;
                record_pr(&self.store, &task.id, &url);
                match goes_to {
                    Some(b) if self.base_is_gone(repo_p, &b, base).await? => {
                        self.point_at(task, repo_p, base, &url).await?;
                    }
                    Some(_) => self.refresh_text(task, repo_p, base, &url).await,
                    None => {}
                }
                return Ok(Some(url));
            }
            Past::Needs(Some(ended)) => self.note(
                &task.id,
                format!("{branch} has work since its last PR, so it gets a new one: {ended}."),
            )?,
            Past::Needs(None) => {}
        }
        if let Some((pr, anothers)) = self.stands_in(task, repo_p, branch, &base.branch).await? {
            let all_its_own = !anothers && self.is_all_its_own(task, repo_p, branch, &pr).await?;
            let (url, state) = (pr.url, pr.state.to_lowercase());
            self.note(&task.id, elsewhere::none_of_its_own(branch, &url, &state))?;
            if all_its_own {
                self.note(&task.id, format!("{ALL_ITS_OWN}: {url}"))?;
            }
            // What waits for its merge would else wait for a PR that never comes (round 152, 12/26).
            record_pr(&self.store, &task.id, &url);
            return Ok(None);
        }
        if self.went_there(task, repo_p, branch).await? {
            return Ok(None);
        }
        let text = self.whole_text(task, repo_p, base).await?;
        let hook = self.skipped_hook(repo_p).await;
        let body = signed(By::Captain, &text.title, &text.body);
        let new = NewPr {
            branch,
            base: &base.branch,
            title: &text.title,
            body: &body,
            draft: mode == PullRequestMode::Draft,
        };
        let mut created = self.create_pr(repo_p, &new).await;
        // The `gh` of a daemon that was killed runs on, and can open the PR between the look above
        // and here; one that timed out may have opened it too.
        if created.is_err()
            && let Ok(Some(pr)) = self.last_pr(repo_p, branch).await
            && pr.state == "OPEN"
        {
            // From before the PR below was merged, it can still go against that one's branch.
            if self.base_is_gone(repo_p, &pr.base_ref_name, base).await? {
                self.point_at(task, repo_p, base, &pr.url).await?;
            }
            created = Ok(pr.url);
        }
        let url = match created {
            Ok(url) => url,
            Err(why) => {
                // An origin on this disk (a test setup, a bare repo) has no PRs: an ask about gh was
                // noise (Mac mini 12/17), and stopping at the push left the default branch behind,
                // so the next tree started from old code (#347). The tree lands locally instead.
                if self.worktrees.local_origin_dir(repo_p).await.is_some() {
                    if self.waits_for_below(task, repo_p).await? {
                        return Ok(None);
                    }
                    self.note(
                        &task.id,
                        format!("Pushed {branch} to origin, a local repository: no PR to open."),
                    )?;
                    // A subtask lands with its whole tree, unless that is in another repository.
                    if lands_alone(task) {
                        let base = self.worktrees.default_branch(repo_p).await;
                        self.land_tree(task, repo_p, branch, &base).await?;
                    }
                    return Ok(None);
                }
                // The PR below was merged since, and its branch deleted with it, as GitHub does where
                // that is set: what waited for this one stood still behind a card (random plan, 12/27).
                if why.contains(BASE_GONE)
                    && base.below.is_some()
                    && let Some(went) = self.went_into(repo_p, &base.branch).await?
                    && went.into != base.branch
                {
                    return Box::pin(self.push_unit(task, repo_p, mode)).await;
                }
                if let Some(now) = self.renamed_base(repo_p, base, &why).await {
                    return Box::pin(self.open_pr(task, repo_p, branch, &now, mode)).await;
                }
                self.not_sent(
                    task,
                    &format!("Pushed {branch}, but gh could not open a PR: {why}"),
                )?;
                return Ok(None);
            }
        };
        // Same prefix as an attached PR, so the task's Links show it.
        let draft = if new.draft { ", draft" } else { "" };
        self.note(
            &task.id,
            format!(
                "PR attached (opened by Quoll{draft}): {url}{}",
                hook.in_history()
            ),
        )?;
        record_pr(&self.store, &task.id, &url);
        tracing::info!(task = task.id, url, "finished tree shipped");
        Ok(Some(url))
    }

    /// Where a PR goes that GitHub refused (`why`) since the default branch has another name now.
    async fn renamed_base(&self, repo_p: &Path, base: &Base, why: &str) -> Option<Base> {
        let refused = why.contains(BASE_GONE) && base.below.is_none();
        if !refused || !self.worktrees.default_renamed(repo_p, &base.branch).await {
            return None;
        }
        Some(Base {
            branch: self.worktrees.default_branch(repo_p).await,
            also: base.also.clone(),
            ..Base::default()
        })
    }
}
