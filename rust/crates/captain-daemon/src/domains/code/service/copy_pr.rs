//! `code.copy` with `pr` (1.108.0): the same copy for any pull request. "Open that PR in `GoLand`" ended
//! with a `git reset --soft` the person had to run themselves, as the chat agent may not reset (Luke
//! 12/30). Read from GitHub again each time, so the copy follows the PR.

use std::path::{Path, PathBuf};

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::Code;
use super::copy::CopyOut;
use crate::domains::git::cmd::{GhOptions, NOT_THEIRS, git, run_gh};
use crate::domains::git::ship::pr_buttons::failed;
use crate::domains::git::worktrees::Change;

/// What GitHub says of a PR (`GET /repos/…/pulls/<number>`).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Pr {
    pub base: At,
    pub merged: bool,
    pub merge_commit_sha: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct At {
    pub r#ref: String,
    pub sha: String,
}

/// `host/owner/name` and the number.
fn parts(url: &str) -> Option<(&str, u64)> {
    let (repo, rest) = url.strip_prefix("https://")?.split_once("/pull/")?;
    let number = rest.split(['/', '?', '#']).next()?.parse().ok()?;
    (repo.split('/').count() == 3 && repo.split('/').all(|p| !p.is_empty()))
        .then_some((repo, number))
}

async fn look(repo: &str, number: u64) -> Result<Pr, CaptainError> {
    let (host, name) = repo.split_once('/').unwrap_or_default();
    let path = format!("repos/{name}/pulls/{number}");
    let args = ["api", "--hostname", host, &path];
    let out = Box::pin(run_gh(&args, &GhOptions::default())).await;
    if out.code != 0 {
        return Err(failed(&out));
    }
    serde_json::from_str(&out.stdout)
        .map_err(|_| CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read"))
}

impl Code {
    pub(super) async fn copy_of_pr(
        &self,
        url: &str,
        repo: Option<&str>,
    ) -> Result<CopyOut, CaptainError> {
        let (name, number) = parts(url).ok_or_else(|| {
            let said = "give the PR's full URL, https://…/pull/<number>";
            CaptainError::new(ErrorCode::Validation, said)
        })?;
        let (dir, remote) = self.clone_of(name, repo).await?;
        let pr = look(name, number).await?;
        self.show_pr(&dir, &remote, name, number, &pr).await
    }

    /// The person's clone of the repository, and its remote for it.
    pub(super) async fn clone_of(
        &self,
        name: &str,
        repo: Option<&str>,
    ) -> Result<(PathBuf, String), CaptainError> {
        let trees = &self.worktrees;
        let dirs = if let Some(repo) = repo {
            vec![PathBuf::from(trees.resolve_repo(Some(repo)).await?)]
        } else {
            let all = trees.repos().await?;
            let ws = PathBuf::from(&all.workspace);
            let itself = all.workspace_is_repo.then(|| ws.clone());
            let inside = all.repos.iter().map(|r| ws.join(r));
            itself.into_iter().chain(inside).collect()
        };
        for dir in dirs {
            if let Some(remote) = trees.remote_for(&dir, name).await {
                return Ok((trees.main_of(&dir).await, remote));
            }
        }
        let said = repo.map_or_else(
            || format!("no clone of {name} in the workspace"),
            |r| format!("{r} has no remote for {name}"),
        );
        Err(CaptainError::new(ErrorCode::NotFound, said)
            .with_hint("name its folder with --repo <absolute path>"))
    }

    pub(super) async fn show_pr(
        &self,
        dir: &Path,
        remote: &str,
        name: &str,
        number: u64,
        pr: &Pr,
    ) -> Result<CopyOut, CaptainError> {
        let cwd = dir.to_string_lossy().into_owned();
        let _one = self.copying.lock().await;
        let head = format!("refs/pull/{number}/head");
        let head = self.fetched(dir, remote, &head).await?;
        // Once it is merged, the branch holds the change: what it was merged into comes before that.
        let merged = pr.merge_commit_sha.as_deref().filter(|_| pr.merged);
        let into = if let Some(sha) = merged {
            let landed = self.fetched(dir, remote, sha).await?;
            format!("{landed}^1")
        } else {
            let branch = format!("refs/heads/{}", pr.base.r#ref);
            match self.fetched(dir, remote, &branch).await {
                Ok(tip) => tip,
                // The branch is gone.
                Err(_) => self.fetched(dir, remote, &pr.base.sha).await?,
            }
        };
        let mut base = self.fork_of(dir, remote, name, [&into, &head]).await?;
        // Pushed to the branch itself, it is all in what it was merged into.
        if merged.is_some_and(|sha| sha == head) || merged.is_some() && base == head {
            let before = self.fetched(dir, remote, &pr.base.sha).await?;
            base = self.fork_of(dir, remote, name, [&before, &head]).await?;
        }
        let tree = format!("{head}^{{tree}}");
        let tree = self.g(&cwd, &["rev-parse", "--verify", &tree]).await?;
        let files = self.files_between(&cwd, &base, &tree).await?;
        let short = name.rsplit('/').next().unwrap_or(name);
        let change = Change {
            key: format!("{name}#{number}"),
            name: format!("{short}-{number}"),
            repo: dir.into(),
            base,
            tree,
            from: None,
        };
        let copy = self.worktrees.review_copy(&change).await?;
        Ok(CopyOut {
            path: copy.path.to_string_lossy().into_owned(),
            kind: "copy",
            task_id: None,
            note: None,
            files,
            pending: 0,
            edited: copy.edited.map(|p| p.to_string_lossy().into_owned()),
        })
    }

    /// The commit that the two parted at. A clone made with `--depth` can lack what lies between, so
    /// GitHub is asked then: most PRs could not be opened there (exploratory test, 12/30).
    async fn fork_of(
        &self,
        dir: &Path,
        remote: &str,
        name: &str,
        [into, head]: [&str; 2],
    ) -> Result<String, CaptainError> {
        let cwd = dir.to_string_lossy();
        let args = ["merge-base", into, head];
        let here = self.raw(&cwd, &args, None).await;
        if here.code == 0 {
            return Ok(here.stdout.trim().to_owned());
        }
        let shallow = self
            .g(&cwd, &["rev-parse", "--is-shallow-repository"])
            .await?;
        if shallow != "true" {
            let said = "it has no commit in common with the branch it goes into";
            return Err(CaptainError::new(ErrorCode::NotFound, said));
        }
        let into = self.g(&cwd, &["rev-parse", "--verify", into]).await?;
        let (host, repo) = name.split_once('/').unwrap_or_default();
        let path = format!("repos/{repo}/compare/{into}...{head}?per_page=1");
        let jq = ".merge_base_commit.sha";
        let args = ["api", "--hostname", host, &path, "--jq", jq];
        let out = Box::pin(run_gh(&args, &GhOptions::default())).await;
        if out.code != 0 {
            return Err(failed(&out));
        }
        self.fetched(dir, remote, out.stdout.trim()).await
    }

    /// The commit `what` is on the remote. Through a ref of Quoll's own, which goes again: the
    /// person's branches and `FETCH_HEAD` stay as they are.
    async fn fetched(&self, dir: &Path, remote: &str, what: &str) -> Result<String, CaptainError> {
        const HERE: &str = "refs/captain/review";
        let cwd = dir.to_string_lossy();
        let mut opts = self.opts(&cwd, None);
        opts.network = true;
        let spec = format!("+{what}:{HERE}");
        let args = [
            "fetch",
            "--quiet",
            "--no-tags",
            NOT_THEIRS,
            "--refmap=",
            remote,
            &spec,
        ];
        let out = Box::pin(git(dir, &args, &opts)).await;
        if out.code != 0 {
            let said = format!("could not fetch {what}: {}", out.stderr.trim());
            return Err(CaptainError::new(ErrorCode::Internal, said));
        }
        let sha = format!("{HERE}^{{commit}}");
        let sha = self.g(&cwd, &["rev-parse", "--verify", &sha]).await;
        self.raw(&cwd, &["update-ref", "-d", HERE], None).await;
        sha
    }
}

#[cfg(test)]
#[path = "copy_pr_tests.rs"]
mod tests;
