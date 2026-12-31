//! `captain.openPr` (1.100): a draft PR from a branch of the person's own that is on origin already. It
//! pushes nothing and belongs to no task. Whether they asked for it, and for which branch, is
//! `captain/service/open_told.rs`.

use std::path::Path;

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::open_pr::{Opened, refuse};
use super::{NewPr, ShipTrees};
use crate::domains::captain::service::open_told::{Wanted, not_told_to_open};
use crate::domains::captain::service::push_second_look::{Going, PUSH};
use crate::domains::captain::service::push_told::UNCLEAR;
use crate::domains::git::cmd::{GitOptions, git};

#[derive(Debug, Deserialize)]
pub struct Params {
    pub branch: String,
    pub repo: Option<String>,
    pub words: String,
    pub title: Option<String>,
    pub body: Option<String>,
}

fn ask_first(branch: &str) -> String {
    format!(
        "ask them on a card: `capi ask create \"Open a draft PR from {branch}?\" --route-to user --options \"Open the PR\" --options \"Leave it\"` (in their language, with the branch's name), then run this again with their answer as --words. When you do not know which branch they mean, ask that instead, with a choice for each"
    )
}

/// The second in `refs/heads/x@{1767132042} branch: Created from HEAD`, in ms.
fn made_at(line: &str) -> Option<i64> {
    let (_, rest) = line.split_once("@{")?;
    let secs: i64 = rest.split_once('}')?.0.parse().ok()?;
    Some(secs * 1000)
}

impl ShipTrees {
    pub async fn open_from_named(&self, p: &Params) -> Result<Opened, CaptainError> {
        let repo = self.repo_of_theirs(p.repo.as_deref()).await?;
        let repo_p = Path::new(&repo);
        let base = self.worktrees.default_branch(repo_p).await;
        let branch = p.branch.as_str();
        if branch == base {
            return Err(refuse(
                format!("{branch} is the default branch: a PR goes into it, not from it"),
                "name the branch with the work",
            ));
        }
        let (current, mut all) = self.branches(repo_p).await;
        all.retain(|b| *b != base);
        let wanted = Wanted {
            branch,
            repo: &repo,
            current: &current,
            all: &all,
            made_ms: self.made_and_pushed(repo_p, branch).await,
        };
        let look = |read: Option<&str>| {
            let now = self.rt.clock.now_ms();
            (self.store).query(|c| not_told_to_open(c, wanted, &p.words, now, read))
        };
        let mut no = look(None)?;
        if no == Some(UNCLEAR) {
            let going = Going {
                rules: &PUSH,
                what: format!("open a draft PR from the branch {branch}, which is on GitHub"),
                others: all.iter().filter(|b| *b != branch).cloned().collect(),
            };
            let read = self.push_read.order(&self.rt, &self.store, &going).await;
            if let Some(quote) = read {
                no = look(Some(&quote))?;
            }
        }
        if let Some(why) = no {
            return Err(
                CaptainError::new(ErrorCode::Forbidden, format!("Not opened: {why}"))
                    .with_hint(ask_first(branch)),
            );
        }
        self.must_be_pushed(repo_p, branch).await?;
        if let Some(url) = self.pr_of(repo_p, branch, "open").await? {
            return Ok(Opened {
                url,
                created: false,
                branch: branch.to_owned(),
                base,
            });
        }
        let title = match &p.title {
            Some(t) => t.clone(),
            None => self.last_subject(repo_p, branch).await,
        };
        let new = NewPr {
            branch,
            base: &base,
            title: &title,
            body: p.body.as_deref().unwrap_or_default(),
            draft: true,
        };
        let url = self.create_pr(repo_p, &new).await.map_err(|why| {
            CaptainError::new(
                ErrorCode::Internal,
                format!("gh could not open a PR from {branch}: {why}"),
            )
        })?;
        tracing::info!(branch, url, "PR opened from a branch the person named");
        Ok(Opened {
            url,
            created: true,
            branch: branch.to_owned(),
            base,
        })
    }

    /// Only a repository of the workspace: a path elsewhere is not one they gave Quoll.
    async fn repo_of_theirs(&self, repo: Option<&str>) -> Result<String, CaptainError> {
        let top = self.worktrees.resolve_repo(repo).await?;
        let known = self.worktrees.repos().await?;
        let workspace = Path::new(&known.workspace);
        let same = |dir: &Path| dir.canonicalize().is_ok_and(|d| d == Path::new(&top));
        if known.repos.iter().any(|r| same(&workspace.join(r)))
            || (known.workspace_is_repo && same(workspace))
        {
            return Ok(top);
        }
        Err(refuse(
            format!("{top} is not a repository of the workspace"),
            "`capi repos` lists them by the name to give",
        ))
    }

    /// The branch checked out, and every branch here or on origin, by its plain name.
    async fn branches(&self, repo_p: &Path) -> (String, Vec<String>) {
        let opts = self.worktrees.git_options(repo_p);
        let head = Box::pin(git(repo_p, &["branch", "--show-current"], &opts)).await;
        let theirs = self.worktrees.remote_ref(repo_p, "").await;
        let args = [
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/",
            &theirs,
        ];
        let refs = Box::pin(git(repo_p, &args, &opts)).await;
        let mut all: Vec<String> = (refs.stdout.lines())
            .filter_map(|r| {
                r.strip_prefix("refs/heads/")
                    .or(r.strip_prefix(theirs.as_str()))
            })
            .filter(|b| *b != "HEAD")
            .map(str::to_owned)
            .collect();
        all.sort_unstable();
        all.dedup();
        (head.stdout.trim().to_owned(), all)
    }

    /// When the branch was made in this repository, if GitHub first heard of it by a push from here.
    /// One fetched from there may be anybody's.
    async fn made_and_pushed(&self, repo_p: &Path, branch: &str) -> Option<i64> {
        let opts = self.worktrees.git_options(repo_p);
        let first = async |name: String| {
            let args = [
                "reflog",
                "show",
                "--date=unix",
                "--format=%gd %gs",
                &name,
                "--",
            ];
            let log = Box::pin(git(repo_p, &args, &opts)).await;
            log.stdout.lines().last().map(str::to_owned)
        };
        let there = self.worktrees.remote_ref(repo_p, branch).await;
        if !first(there).await?.ends_with("update by push") {
            return None;
        }
        first(format!("refs/heads/{branch}"))
            .await
            .and_then(|line| made_at(&line))
    }

    async fn must_be_pushed(&self, repo_p: &Path, branch: &str) -> Result<(), CaptainError> {
        let opts = GitOptions {
            network: true,
            ..self.worktrees.git_options(repo_p)
        };
        let remote = self.worktrees.remote_name(repo_p).await;
        let full = format!("refs/heads/{branch}");
        let seen = Box::pin(git(
            repo_p,
            &["ls-remote", "--heads", &remote, &full],
            &opts,
        ))
        .await;
        if seen.code != 0 {
            let why = seen.stderr.trim();
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                format!("Could not ask {remote} for {branch}: {why}"),
            ));
        }
        if seen.stdout.trim().is_empty() {
            return Err(refuse(
                format!("{branch} is not on {remote}, and this command pushes nothing"),
                "tell them that the branch is not pushed yet; once it is, run this again",
            ));
        }
        Ok(())
    }

    /// The newest commit's subject, as GitHub suggests for a title.
    async fn last_subject(&self, repo_p: &Path, branch: &str) -> String {
        let opts = self.worktrees.git_options(repo_p);
        let tip = self.worktrees.remote_ref(repo_p, branch).await;
        let log = Box::pin(git(
            repo_p,
            &["log", "-1", "--format=%s", &tip, "--"],
            &opts,
        ))
        .await;
        let subject = log.stdout.trim();
        if subject.is_empty() { branch } else { subject }.to_owned()
    }
}
