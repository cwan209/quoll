//! Packages of a tree's own worktree. It is set up when it is made, and then its subtasks' work is
//! merged into it: with a dependency one of them added, the finished tree failed its check with
//! "vitest: not found", for want of an install no agent was there to do (exploratory test 12/27).

use std::path::Path;
use std::time::SystemTime;

use super::Worktrees;
use super::prepare::LOCKFILES;

/// What the package managers write at the end of an install; `node_modules` itself for the others.
const DONE: [&str; 6] = [
    "node_modules/.package-lock.json",
    "node_modules/.modules.yaml",
    "node_modules/.yarn-integrity",
    "node_modules/.yarn-state.yml",
    ".yarn/install-state.gz",
    "node_modules",
];

impl Worktrees {
    /// The installs that the lockfiles in `path` are newer than. None where the person sets
    /// worktrees up by commands of their own: those may be meant for a new one only.
    pub async fn stale_installs(&self, path: &Path, repo: &Path) -> Vec<String> {
        let plan = self.setup_plan(repo);
        if plan.commands.is_some() || !plan.auto {
            return Vec::new();
        }
        let all = self.auto_installs(path).await;
        all.into_iter()
            .filter(|i| is_stale(&path.join(&i.folder)))
            .map(|i| i.command)
            .collect()
    }

    /// `install` with no other install beside it: some package managers break each other's cache.
    pub async fn install_alone<T>(&self, install: impl Future<Output = T>) -> T {
        self.installing.alone(install).await
    }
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
