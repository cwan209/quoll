//! A task's branch that somebody only rebased on origin: GitHub's "Update with rebase", or
//! `git rebase` and a force push. Its commits have new names there and all their changes are still
//! in, so nobody has anything to decide (random walk, 12/30).

use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::restack::{Restacked, Theirs};

impl Worktrees {
    /// Whether every commit that `had` has and `theirs` lacks is there under another name.
    pub(super) async fn only_rebased(
        &self,
        repo: &Path,
        had: &str,
        theirs: &str,
    ) -> Result<bool, CaptainError> {
        let by_change = self.raw(repo, &["cherry", theirs, had]).await;
        let mut lines = by_change.stdout.lines().peekable();
        if by_change.code != 0 || lines.peek().is_none() || lines.any(|l| !l.starts_with("- ")) {
            return Ok(false);
        }
        let merges = ["rev-list", "--merges", "--count", had, "--not", theirs];
        if self.g(repo, &merges).await? == "0" {
            return Ok(true);
        }
        // A rebase leaves merges out, and with them what was solved in one: compare the files.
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
        let differs = ["diff", "--quiet", "--no-ext-diff", &on_main, theirs, "--"];
        Ok(self.raw(repo, &differs).await.code == 0)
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
        let message = format!("Merge {}/{branch}", self.remote_name(repo).await);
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
