//! All worktrees of a repository share its `.git/config`. A test run from a git hook has `GIT_DIR`
//! set, so its `git init --bare` or `git config` lands there: that made this very repository
//! `core.bare=true` once. The agent and Quoll work on in their worktrees and notice nothing, but in
//! the person's checkout every command fails: "this operation must be run in a work tree"
//! (exploratory test, 12/27).

use std::path::Path;

use super::pin::refs;
use super::{Worktrees, exists};

impl Worktrees {
    /// Makes the person's checkout one again, when its files are there and the config denies it.
    /// `new`: a worktree is about to be made.
    pub(super) async fn mind_checkout(&self, repo: &Path, new: bool) {
        let Some(common) = self.common_dir(repo).await else {
            return;
        };
        let common = Path::new(&common);
        self.mind_settings(repo, common, new).await;
        // Any other name is a bare repository or one with its checkout elsewhere, on purpose.
        let Some(checkout) = common.parent().filter(|_| common.ends_with(".git")) else {
            return;
        };
        let config = common.join("config").to_string_lossy().into_owned();
        let bare = ["config", "--file", &config, "--bool", "core.bare"];
        if self.raw(repo, &bare).await.stdout.trim() == "true"
            && exists(&common.join("index"))
            && self.has_files(repo, checkout).await
        {
            self.correct(repo, &config, &["core.bare", "false"]).await;
        }
        let place = ["config", "--file", &config, "core.worktree"];
        let place = self.raw(repo, &place).await.stdout.trim().to_owned();
        // Relative to the git directory. A place of the person's own is left alone.
        let place = (!place.is_empty()).then(|| common.join(place));
        let real = self.d.worktrees_dir.canonicalize().ok();
        let ours = |p: &Path| {
            p.starts_with(&self.d.worktrees_dir) || real.as_ref().is_some_and(|r| p.starts_with(r))
        };
        if place.is_some_and(|p| ours(&p) || !exists(&p)) {
            let unset = ["--unset-all", "core.worktree"];
            self.correct(repo, &config, &unset).await;
        }
    }

    /// Someone who keeps only worktrees sets `core.bare` too, but has no files beside `.git`.
    async fn has_files(&self, repo: &Path, checkout: &Path) -> bool {
        let top = self
            .raw(repo, &["ls-tree", "-z", "--name-only", "HEAD"])
            .await;
        let mut names = top.stdout.split('\0').filter(|n| !n.is_empty());
        names.any(|n| checkout.join(n).symlink_metadata().is_ok())
    }

    pub(super) async fn correct(&self, repo: &Path, config: &str, change: &[&str]) {
        let mut args = vec!["config".to_owned(), "--file".to_owned(), config.to_owned()];
        args.extend(change.iter().map(|s| (*s).to_owned()));
        let r = self.raw(repo, &refs(&args)).await;
        tracing::warn!(
            repo = %repo.display(), change = change.join(" "), code = r.code,
            "the repository's config was put right"
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::{Fx, fx};
    use crate::testkit::{create, sh_git};

    /// A task whose agent set `args` from its worktree, and handed over.
    async fn after(args: &[&str]) -> (Fx, std::path::PathBuf) {
        let f = fx();
        let id = create(&f.store, json!({"title": "t"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let mut all = vec!["config"];
        all.extend(args.iter().map(|a| if *a == "HERE" { &w.path } else { *a }));
        sh_git(std::path::Path::new(&w.path), &all);
        f.wt.settle_branch(&id).await.unwrap();
        let repo = f.tmp.path().join("ws");
        (f, repo)
    }

    #[tokio::test]
    async fn the_persons_checkout_works_after_an_agents_test_made_it_bare() {
        let (_f, repo) = after(&["core.bare", "true"]).await;
        assert_eq!(sh_git(&repo, &["status", "--short"]), "");
    }

    #[tokio::test]
    async fn and_when_it_was_pointed_at_a_worktree_or_at_nothing() {
        for place in ["HERE", "/nowhere/at/all"] {
            let (_f, repo) = after(&["core.worktree", place]).await;
            let top = sh_git(&repo, &["rev-parse", "--show-toplevel"]);
            assert_eq!(
                std::path::Path::new(top.trim()),
                repo.canonicalize().unwrap()
            );
        }
    }

    #[tokio::test]
    async fn a_repository_kept_without_files_stays_bare() {
        let f = fx();
        let repo = f.tmp.path().join("ws");
        for e in std::fs::read_dir(&repo).unwrap().flatten() {
            if e.file_name() != ".git" {
                std::fs::remove_file(e.path())
                    .or_else(|_| std::fs::remove_dir_all(e.path()))
                    .unwrap();
            }
        }
        sh_git(&repo, &["config", "core.bare", "true"]);
        f.wt.mind_checkout(&repo, false).await;
        assert_eq!(sh_git(&repo, &["config", "core.bare"]).trim(), "true");
    }
}
