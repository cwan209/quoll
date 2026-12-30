//! Moves a task's branch on, also while its agent commits to it.

use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::restack::Restacked;

/// How often an agent's commit may come in between.
const TRIES: usize = 3;

impl Worktrees {
    /// Moves a branch to `new`, a commit on top of it, with its files where it is checked out.
    pub(in crate::domains::git) async fn advance(
        &self,
        repo: &Path,
        unit: &Task,
        full: &str,
        old: &str,
        new: &str,
    ) -> Result<Restacked, CaptainError> {
        let live = self
            .record_of(&unit.id)?
            .filter(|r| r.removed_at.is_none() && Path::new(&r.path).is_dir());
        let Some(rec) = live else {
            self.g(repo, &["update-ref", full, new, old]).await?;
            return Ok(Restacked::Done);
        };
        let cwd = Path::new(&rec.path);
        let aside = self.copy_aside(&unit.id, cwd, new).await?;
        let (mut old, mut new) = (old.to_owned(), new.to_owned());
        for _ in 0..TRIES {
            let ff = ["merge", "--ff-only", "--quiet", &new];
            let r = match self.merge_whole(cwd, &new, &ff).await {
                Ok(r) => r,
                Err(e) => return Ok(Restacked::Busy(e.body.message.clone())),
            };
            if r.code == 0 {
                self.keep_aside(&unit.id, "the default branch", aside)?;
                return Ok(Restacked::Done);
            }
            // Asked of a person, "cannot be merged" was over before they read it (random walk, 12/30).
            let now = self.g(repo, &["rev-parse", full]).await?;
            if now == old || !self.is_ancestor(repo, &old, &now).await {
                return Ok(Restacked::Busy(r.stderr.trim().to_owned()));
            }
            let said = self.g(repo, &["log", "-1", "--format=%s", &new]).await?;
            new = match self.merged_commit(repo, &now, &new, None, &said).await? {
                Ok(sha) => sha,
                Err(files) => return Ok(Restacked::Conflicts(files)),
            };
            old = now;
        }
        Ok(Restacked::Busy(
            "the agent keeps committing to the branch".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::restack::tests::stack;
    use super::*;
    use crate::testkit::{commit_file, sh_git};

    #[tokio::test]
    async fn a_commit_the_agent_made_meanwhile_stays_in() {
        let s = stack().await;
        let full = format!("refs/heads/{}", s.worktrees.branch_of(&s.upper.id));
        let head = || sh_git(&s.upper_dir, &["rev-parse", "HEAD"]);
        let old = head();
        commit_file(&s.upper_dir, "theirs.txt", "theirs\n");
        let new = head();
        sh_git(&s.upper_dir, &["reset", "-q", "--hard", &old]);
        commit_file(&s.upper_dir, "agent.txt", "agent\n");
        let to = |new: String| {
            let (s, full, old) = (&s, &full, &old);
            async move {
                let done = s.worktrees.advance(&s.repo, &s.upper, full, old, &new);
                done.await.unwrap()
            }
        };
        assert_eq!(to(new.clone()).await, Restacked::Done);
        assert!(s.upper_dir.join("theirs.txt").exists());
        assert!(s.upper_dir.join("agent.txt").exists());
        assert_eq!(sh_git(&s.upper_dir, &["status", "--porcelain"]), "");

        // The same file on both sides is for an agent to solve.
        sh_git(&s.upper_dir, &["reset", "-q", "--hard", &old]);
        commit_file(&s.upper_dir, "theirs.txt", "other\n");
        let mine = head();
        assert_eq!(
            to(new).await,
            Restacked::Conflicts(vec!["theirs.txt".into()])
        );
        assert_eq!(head(), mine);
    }
}
