//! A task's branch that somebody only rebased on origin: GitHub's "Update with rebase", or
//! `git rebase` and a force push. Its commits have new names there and all their changes are still
//! in, so nobody has anything to decide (random walk, 12/30).

use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::merge_subject::merge_of_remote;
use super::restack::{Restacked, Theirs};

impl Worktrees {
    /// Whether nothing of `had` is missing in `theirs`: each commit is there under another name, or
    /// one of its commits has the very files that `had` would have on the same main.
    pub(super) async fn only_rebased(
        &self,
        repo: &Path,
        had: &str,
        theirs: &str,
    ) -> Result<bool, CaptainError> {
        let by_change = self.raw(repo, &["cherry", theirs, had]).await;
        let mut lines = by_change.stdout.lines().peekable();
        let each = by_change.code == 0 && lines.peek().is_some();
        let merges = ["rev-list", "--merges", "--count", had, "--not", theirs];
        if each && lines.all(|l| l.starts_with("- ")) && self.g(repo, &merges).await? == "0" {
            return Ok(true);
        }
        // A rebase leaves merges out, and with them what was solved in one. And the commits of a PR
        // below that was squashed have no counterpart by name or change (exploratory round 287).
        // With origin's main: the person's own is as old as their last pull, and what was new on it
        // looked like somebody's change (exploratory round 286).
        let main = match self.fetch_default(repo).await {
            Ok((_, onto)) => onto,
            Err(_) => self.default_ref(repo).await,
        };
        let shared = self.raw(repo, &["merge-base", theirs, &main]).await;
        if shared.stdout.trim().is_empty() {
            return Ok(false);
        }
        let on_main = self.merged_commit(repo, had, shared.stdout.trim(), None, "same?");
        let Ok(on_main) = on_main.await? else {
            return Ok(false);
        };
        let tree = self.tree_of(repo, &on_main).await?;
        if self.tree_of(repo, theirs).await? == tree {
            return Ok(true);
        }
        // Somebody may have added to it since. Not older ones of main's: a task that takes back a
        // commit of main has the files from before it.
        let since = ["log", "-n", "50", "--format=%T", theirs, "--not", &main];
        Ok(self.g(repo, &since).await?.lines().any(|t| t == tree))
    }

    async fn tree_of(&self, repo: &Path, commit: &str) -> Result<String, CaptainError> {
        self.g(repo, &["rev-parse", &format!("{commit}^{{tree}}")])
            .await
    }

    /// Puts what is new in `unit`'s branch on top of the rebased one. `seen`: every commit that
    /// branch was at on origin, newest first.
    pub(super) async fn take_rebased(
        &self,
        repo: &Path,
        unit: &Task,
        seen: &[&str],
        theirs: &str,
    ) -> Result<Theirs, CaptainError> {
        let branch = self.branch_of(&unit.id);
        let full = format!("refs/heads/{branch}");
        let now = self.g(repo, &["rev-parse", theirs]).await?;
        let mut had = None;
        for sha in seen {
            if self.is_ancestor(repo, sha, &full).await {
                had = Some(*sha);
                break;
            }
        }
        // The agent rewrote them as well: nothing says which of the two is meant.
        let Some(had) = had else {
            return Ok(Theirs::Rewritten(now));
        };
        // Git would compare both with main as it was before, where every commit is new on both
        // sides: a line changed again since would conflict with its own older self.
        let base = (!self.is_ancestor(repo, had, &now).await).then_some(had);
        let old = self.g(repo, &["rev-parse", &full]).await?;
        let message = merge_of_remote(&self.remote_name(repo).await, &branch);
        let new = match self.merged_commit(repo, &old, &now, base, &message).await? {
            Ok(sha) => sha,
            Err(files) => return Ok(Theirs::Conflicts(files)),
        };
        Ok(match self.advance(repo, unit, &full, &old, &new).await? {
            Restacked::Busy(why) => Theirs::Busy(why),
            Restacked::Conflicts(files) => Theirs::Conflicts(files),
            Restacked::Done => Theirs::Rebased,
        })
    }
}
