//! Submodules of a new worktree. Git leaves their folders empty there, so a check that builds with
//! one failed in every tree (exploratory test 12/27). Those the person has checked out are filled
//! from the person's own copy: no network, no login, and most of the files on disk only once.

use std::path::{Component, Path, PathBuf};

use captain_protocol::CaptainError;

use super::super::{Worktrees, internal};
use super::{MAX_DEPTH, is_dir, links};
use crate::domains::git::cmd::git_ok;

/// A clone of a file path, which git refuses for submodules unless told.
const LOCAL: [&str; 2] = ["-c", "protocol.file.allow=always"];
const REMOTES: &str = "+refs/remotes/origin/*:refs/remotes/origin/*";

impl Worktrees {
    /// Fills the empty submodules of the worktree at `path`; what to note about it.
    pub(in super::super) async fn fill_submodules(
        &self,
        path: &Path,
        repo: &Path,
    ) -> Option<String> {
        let mut todo = vec![(PathBuf::new(), 0)];
        let (mut done, mut left) = (Vec::new(), Vec::new());
        while let Some((at, depth)) = todo.pop() {
            let (own, theirs) = (path.join(&at), repo.join(&at));
            let Ok(staged) = self.sub_git(&own, &["ls-files", "--stage", "-z"]).await else {
                continue;
            };
            for (sub, sha) in links(&staged) {
                let name = at.join(&sub);
                // One the person does not use, or the branch has at another place.
                if !theirs.join(&sub).join(".git").exists() {
                    continue;
                }
                if self.is_filled(&own, &theirs, &sub).await {
                    if depth < MAX_DEPTH {
                        todo.push((name, depth + 1));
                    }
                    continue;
                }
                match self.fill(&own, &theirs, &sub, &sha).await {
                    Ok(()) if depth < MAX_DEPTH => {
                        done.push(format!("`{}`", name.display()));
                        todo.push((name, depth + 1));
                    }
                    Ok(()) => {}
                    Err(e) => {
                        tracing::warn!(submodule = %name.display(), error = %e, "not checked out");
                        left.push(format!("`{}`", name.display()));
                    }
                }
            }
        }
        let mut notes = Vec::new();
        if !done.is_empty() {
            notes.push(format!("checked out the submodule {}.", done.join(", ")));
        }
        if !left.is_empty() {
            let left = left.join(", ");
            notes.push(format!(
                "could not check out the submodule {left}: `git submodule update --init` does it."
            ));
        }
        (!notes.is_empty()).then(|| notes.join(" "))
    }

    async fn fill(
        &self,
        own: &Path,
        theirs: &Path,
        sub: &str,
        sha: &str,
    ) -> Result<(), CaptainError> {
        let (from, to) = (theirs.join(sub), own.join(sub));
        let copy = self
            .sub_git(&from, &["rev-parse", "--absolute-git-dir"])
            .await?;
        // One it does not have would be asked of the copy, which cannot fetch it.
        let commit = format!("{sha}^{{commit}}");
        self.sub_git(&from, &["cat-file", "-e", &commit]).await?;
        let url = self
            .sub_git(&from, &["remote", "get-url", "origin"])
            .await?;
        let name = self.name_of(own, sub).await?;
        self.clear_cut(own, sub, &name).await?;
        let as_url = format!("submodule.{name}.url={copy}");
        let mut args = LOCAL.to_vec();
        args.extend(["-c", &as_url, "submodule", "--quiet", "update"]);
        args.extend(["--init", "--checkout", "--", sub]);
        self.sub_git(own, &args).await?;
        // As a clone of the real one: the person's local branches there are not published, and
        // would count as work of this task.
        let mut args = LOCAL.to_vec();
        args.extend(["fetch", "--quiet", "--prune", "--no-tags", &copy, REMOTES]);
        self.sub_git(&to, &args).await?;
        let heads = ["for-each-ref", "--format=%(refname)", "refs/heads/"];
        for head in self.sub_git(&to, &heads).await?.lines() {
            self.sub_git(&to, &["update-ref", "-d", head]).await?;
        }
        // Last: with the person's copy as its origin it is not done ([`Self::is_filled`]).
        self.sub_git(&to, &["remote", "set-url", "origin", &url])
            .await
            .map(drop)
    }

    /// Whether nothing is to be done for `sub`. One whose making was cut off, by a killed daemon,
    /// has its origin in the person's copy still, or has no repository at all.
    async fn is_filled(&self, own: &Path, theirs: &Path, sub: &str) -> bool {
        let to = own.join(sub);
        if is_empty(&to) || !to.join(".git").exists() {
            return false;
        }
        let git_dir = ["rev-parse", "--absolute-git-dir"];
        let copy = self.sub_git(&theirs.join(sub), &git_dir).await;
        let from = self
            .sub_git(&to, &["config", "--local", "--get", "remote.origin.url"])
            .await;
        !matches!((copy, from), (Ok(c), Ok(f)) if c == f)
    }

    /// Takes away what a cut off making left of `sub`, its repository too: git would go on from it.
    /// No agent was in the worktree yet.
    async fn clear_cut(&self, own: &Path, sub: &str, name: &str) -> Result<(), CaptainError> {
        let git_dir = self
            .sub_git(own, &["rev-parse", "--absolute-git-dir"])
            .await?;
        let failed = |e: std::io::Error| internal(format!("clear {sub}: {e}"));
        let made = Path::new(&git_dir).join("modules").join(name);
        let to = own.join(sub);
        for dir in [&made, &to] {
            if is_dir(dir) {
                std::fs::remove_dir_all(dir).map_err(failed)?;
            }
        }
        std::fs::create_dir_all(&to).map_err(failed)
    }

    async fn name_of(&self, dir: &Path, sub: &str) -> Result<String, CaptainError> {
        let args = ["config", "-z", "-f", ".gitmodules", "--get-regexp"];
        let all = [&args[..], &[r"^submodule\..*\.path$"]].concat();
        let out = self.sub_git(dir, &all).await?;
        let of = |l: &str| {
            let (key, path) = l.split_once('\n')?;
            let key = key.strip_prefix("submodule.")?.strip_suffix(".path")?;
            (path == sub).then(|| key.to_owned())
        };
        // A `=` would end the name on git's command line, and it names a folder to clear.
        let plain = |n: &String| {
            let mut parts = Path::new(n).components();
            !n.contains('=') && parts.all(|c| matches!(c, Component::Normal(_)))
        };
        out.split('\0')
            .find_map(of)
            .filter(plain)
            .ok_or_else(|| internal(format!("{sub} has no name in .gitmodules")))
    }

    /// Git in the worktree itself, or in a submodule: there it finds the repository by itself, which
    /// is the person's or was made here a moment ago.
    async fn sub_git(&self, dir: &Path, args: &[&str]) -> Result<String, CaptainError> {
        let mut opts = self.git_options(dir);
        if !self.is_owned(dir) {
            opts.pin = None;
        }
        Ok(Box::pin(git_ok(dir, args, &opts)).await?)
    }

    /// The submodules in the tree's worktree at `path` that its subtasks' merged work moved or
    /// added, and that are still as before. None where something would be lost by an update.
    pub async fn stale_submodules(&self, path: &Path, repo: &Path) -> Vec<String> {
        let Ok(staged) = self.g(path, &["ls-files", "--stage", "-z"]).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (sub, sha) in links(&staged) {
            let at = path.join(&sub);
            if is_empty(&at) {
                // Empty in the person's checkout too: one they do not use.
                if !repo.join(&sub).exists() {
                    out.push(sub);
                }
                continue;
            }
            let git = async |args: &[&str]| self.sub_git(&at, args).await.unwrap_or_default();
            let head = git(&["rev-parse", "HEAD"]).await;
            let there = [
                "for-each-ref",
                "--count=1",
                "--contains=HEAD",
                "refs/remotes",
                "refs/tags",
            ];
            if head != sha
                && at.join(".git").is_file()
                && git(&["status", "--porcelain"]).await.is_empty()
                && !git(&there).await.is_empty()
            {
                out.push(sub);
            }
        }
        out
    }

    /// Whether git would refuse to move or remove the worktree at `path` for its submodules.
    pub(in super::super) async fn has_submodules(&self, path: &Path) -> bool {
        self.submodules_in(path).await.is_ok_and(|s| !s.is_empty())
    }
}

fn is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none())
}

#[cfg(test)]
#[path = "filled_tests.rs"]
mod tests;
