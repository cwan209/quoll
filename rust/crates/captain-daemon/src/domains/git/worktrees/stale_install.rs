//! Packages of a tree's own worktree. It is set up when it is made, and then its subtasks' work is
//! merged into it: with a dependency one of them added, the finished tree failed its check with
//! "vitest: not found", for want of an install no agent was there to do (exploratory test 12/27).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Worktrees;
use super::prepare::{LOCKFILES, steers_install};
use super::state::is_sha;
use crate::domains::git::cmd::GitPin;

/// What the package managers write at the end of an install; `node_modules` itself for the others.
const DONE: [&str; 6] = [
    "node_modules/.package-lock.json",
    "node_modules/.modules.yaml",
    "node_modules/.yarn-integrity",
    "node_modules/.yarn-state.yml",
    ".yarn/install-state.gz",
    "node_modules",
];

/// Noted in place of the commit when the person's commands did not run through.
const FAILED: &str = "failed";

impl Worktrees {
    /// The installs that the lockfiles in `path` are newer than. Where the person sets worktrees up
    /// by commands of their own (`uv sync`): all of those, once the work since `base` changed what
    /// they install.
    pub async fn stale_installs(&self, path: &Path, repo: &Path, base: &str) -> Vec<String> {
        let plan = self.setup_plan(repo);
        if let Some(own) = plan.commands {
            // With the network away for a moment as the tree began, nobody did it later, and good work
            // failed its check for want of a program (exploratory test, 12/29).
            return if self.setup_failed(path) || self.wants_changed(path, base).await.is_some() {
                own
            } else {
                Vec::new()
            };
        }
        if !plan.auto {
            return Vec::new();
        }
        // These run in the jail of the check.
        let scripts = !self.endless.in_repo(repo);
        let all = self.auto_installs(path, scripts).await;
        let mut stale: Vec<String> = all
            .into_iter()
            .filter(|i| is_stale(&path.join(&i.folder)))
            .map(|i| i.command)
            .collect();
        if let Some(since) = self.wants_changed(path, base).await {
            stale.extend(self.environment_installs(path, &since).await);
        }
        stale
    }

    /// Where the worktree was set up last, first at `base`, then where [`Self::set_up_again`] says, if
    /// a file that names dependencies changed since.
    async fn wants_changed(&self, path: &Path, base: &str) -> Option<String> {
        let last = match self.last_setup(path) {
            Some(at) => std::fs::read_to_string(at).ok(),
            None => return None,
        };
        let since = last.as_deref().filter(|s| is_sha(s)).unwrap_or(base);
        let args = ["diff", "--name-only", "-z", since, "HEAD", "--"];
        let changed = self.g(path, &args).await.unwrap_or_default();
        let any = changed.split('\0').any(names_dependencies);
        any.then(|| since.to_owned())
    }

    /// Whether the person's commands failed when they last ran at `path`.
    pub fn setup_failed(&self, path: &Path) -> bool {
        let last = self
            .last_setup(path)
            .and_then(|at| std::fs::read_to_string(at).ok());
        last.as_deref() == Some(FAILED)
    }

    pub(super) fn note_failed_setup(&self, path: &Path) {
        if let Some(at) = self.last_setup(path)
            && let Err(e) = std::fs::write(&at, FAILED)
        {
            tracing::warn!(file = %at.display(), error = %e, "a failed setup was not noted: it will not run again");
        }
    }

    /// The person's commands ran through on what is committed at `path` now.
    pub async fn set_up_again(&self, path: &Path) {
        let (Some(at), Ok(head)) = (
            self.last_setup(path),
            self.g(path, &["rev-parse", "HEAD"]).await,
        ) else {
            return;
        };
        if let Err(e) = std::fs::write(&at, head.trim()) {
            tracing::warn!(file = %at.display(), error = %e, "a setup was not noted: it will run again");
        }
    }

    /// In git's own folder for the worktree, which goes with it.
    fn last_setup(&self, path: &Path) -> Option<PathBuf> {
        Some(self.git_dir_of(path)?.join("quoll-set-up"))
    }

    pub(super) fn git_dir_of(&self, path: &Path) -> Option<PathBuf> {
        match self.git_options(path).pin {
            Some(GitPin::At { git_dir, .. }) => Some(git_dir),
            _ => None,
        }
    }

    /// `install` with no other install beside it: some package managers break each other's cache.
    pub async fn install_alone<T>(&self, install: impl Future<Output = T>) -> T {
        self.installing.alone(install).await
    }
}

/// Beside those of JavaScript: Python, Ruby, PHP. Go and Rust fetch what they need by themselves.
fn names_dependencies(path: &str) -> bool {
    const NAMES: [&str; 11] = [
        "pyproject.toml",
        "uv.lock",
        "poetry.lock",
        "Pipfile",
        "Pipfile.lock",
        "setup.py",
        "setup.cfg",
        "environment.yml",
        "Gemfile",
        "Gemfile.lock",
        "composer.lock",
    ];
    let name = path.rsplit('/').next().unwrap_or_default();
    let text = Path::new(name)
        .extension()
        .is_some_and(|e| e == "txt" || e == "in");
    let requirements = name.starts_with("requirements") || path.contains("requirements/");
    steers_install(path) || NAMES.contains(&name) || (requirements && text)
}

fn is_stale(dir: &Path) -> bool {
    let at = |f: &&str| -> Option<SystemTime> { dir.join(f).metadata().ok()?.modified().ok() };
    let Some(wanted) = LOCKFILES.iter().filter_map(&at).max() else {
        return false;
    };
    DONE.iter().find_map(at).is_none_or(|done| done < wanted)
}

#[cfg(test)]
mod tests {
    use std::fs::{File, create_dir, write};
    use std::time::Duration;

    use super::*;

    #[test]
    fn files_that_name_dependencies() {
        for p in [
            "uv.lock",
            "api/requirements.txt",
            "requirements/dev.in",
            "requirements-dev.txt",
            "web/package.json",
        ] {
            assert!(names_dependencies(p), "{p}");
        }
        for p in ["", "src/lock.py", "docs/requirements.md", "go.sum"] {
            assert!(!names_dependencies(p), "{p}");
        }
    }

    #[test]
    fn an_install_is_stale_once_the_lockfile_changed() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        write(dir.join("package.json"), "{}").unwrap();
        assert!(!is_stale(dir), "nothing to install from");
        write(dir.join("package-lock.json"), "{}").unwrap();
        assert!(is_stale(dir), "never installed");
        create_dir(dir.join("node_modules")).unwrap();
        write(dir.join("node_modules/.package-lock.json"), "{}").unwrap();
        assert!(!is_stale(dir));
        let later = SystemTime::now() + Duration::from_secs(60);
        let lock = File::options()
            .write(true)
            .open(dir.join("package-lock.json"));
        lock.unwrap().set_modified(later).unwrap();
        assert!(is_stale(dir));
    }
}
