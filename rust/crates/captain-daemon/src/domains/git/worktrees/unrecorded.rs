//! A database put back from an older copy (a backup made before an upgrade, Time Machine) knows
//! nothing of the worktrees made since. Their tasks could not be started any more: the folder "is
//! not a worktree of this repository" (exploratory test, 12/29).

use std::path::Path;

use captain_protocol::CaptainError;

use super::pin::check_registered;
use super::{Worktrees, same_path};

impl Worktrees {
    /// `path` is a whole worktree of `repo` with the task's own branch in it.
    pub(super) async fn is_unrecorded(&self, repo: &Path, path: &Path, branch: &str) -> bool {
        if !path.join(".git").is_file()
            || self.unfinished(path)
            || check_registered(path, repo).is_err()
        {
            return false;
        }
        // Asked in the repository: calls in a worktree need its record.
        let list = self.g(repo, &["worktree", "list", "--porcelain"]).await;
        let own = format!("branch refs/heads/{branch}");
        list.is_ok_and(|all| {
            let mut found = all.split("\n\n").filter(|w| w.lines().any(|l| l == own));
            let at = found.find_map(|w| w.lines().next()?.strip_prefix("worktree "));
            at.is_some_and(|at| same_path(Path::new(at), path))
        })
    }

    /// Where the work on `branch` began: its own commits stay the task's.
    pub(super) async fn base_of_unrecorded(
        &self,
        repo: &Path,
        branch: &str,
    ) -> Result<String, CaptainError> {
        let full = format!("refs/heads/{branch}");
        let default = self.default_ref(repo).await;
        match self.g(repo, &["merge-base", &default, &full]).await {
            Ok(sha) => Ok(sha.trim().to_owned()),
            Err(_) => self.g(repo, &["rev-parse", &full]).await,
        }
    }
}
