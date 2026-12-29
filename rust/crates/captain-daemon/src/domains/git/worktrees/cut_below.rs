//! Somebody took commits out of a stacked PR before it was merged. The branch above was cut from the
//! version that still had them. Compared with what landed only, they were its own work then: they
//! stood in its PR and came to the default branch with it, unsaid (exploratory test, 12/29).

use std::collections::HashSet;
use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Worktrees;

/// What `unit` has of a branch below it that was not in there any more at its merge.
#[derive(Debug, PartialEq, Eq)]
pub struct Cut {
    /// The last commit of that version.
    pub last: String,
    /// Its commits whose change did not land in another commit either, by their first line.
    pub gone: Vec<String>,
}

impl Worktrees {
    /// `landed` is the last commit of the merged PR of `below`, `became` what the merge made of it.
    pub async fn cut_below(
        &self,
        repo: &Path,
        unit: &Task,
        below: &str,
        (landed, became): (&str, &str),
    ) -> Result<Option<Cut>, CaptainError> {
        let Some(rec) = self.record_of(&unit.id)? else {
            return Ok(None);
        };
        let tip = format!("refs/heads/{}", rec.branch);
        let there = self.remote_ref(repo, below).await;
        let merged = self
            .raw(repo, &["log", "-1", "--format=%ct", became, "--"])
            .await;
        let known = ["cat-file", "-e", &format!("{landed}^{{commit}}")];
        let Ok(merged) = merged.stdout.trim().parse::<u64>() else {
            return Ok(None);
        };
        if self.raw(repo, &known).await.code != 0 {
            return Ok(None);
        }
        let Some(own) = self.made_on(repo, &tip, &rec.base_sha).await else {
            return Ok(None);
        };
        let seen = ["log", "-g", "--date=unix", "--format=%H %gd", &there, "--"];
        let seen = self.raw(repo, &seen).await;
        let mut last: Option<&str> = None;
        for (sha, at) in seen.stdout.lines().filter_map(|l| l.split_once(' ')) {
            let at = at.rsplit_once("@{").and_then(|(_, t)| {
                let t = t.strip_suffix('}')?;
                t.parse::<u64>().ok()
            });
            // Pushed after the merge, it is newer work and nobody took it out.
            if at.is_some_and(|t| t <= merged)
                && self.is_ancestor(repo, sha, &tip).await
                && !self.is_ancestor(repo, sha, landed).await
                && !self.holds(repo, sha, &rec.base_sha, &own).await?
                && self.is_ancestor(repo, last.unwrap_or(sha), sha).await
            {
                last = Some(sha);
            }
        }
        let Some(last) = last else {
            return Ok(None);
        };
        let gone = self.g(repo, &["cherry", "-v", landed, last]).await?;
        let gone = gone.lines().filter_map(|l| {
            let (_, first) = l.strip_prefix("+ ")?.split_once(' ')?;
            Some(first.to_owned())
        });
        Ok(Some(Cut {
            last: last.to_owned(),
            gone: gone.collect(),
        }))
    }

    /// The commits made on `branch` itself. Not those it was moved forward to: an agent that takes the
    /// other branch in before its first commit makes none. `None` when nothing says.
    async fn made_on(&self, repo: &Path, branch: &str, start: &str) -> Option<HashSet<String>> {
        let log = ["log", "-g", "--format=%H %gs", branch, "--"];
        let log = self.raw(repo, &log).await;
        let moved = |why: &str| {
            ["branch: ", "reset: "].iter().any(|m| why.starts_with(m))
                || why.ends_with("Fast-forward")
        };
        let made = log.stdout.lines().filter_map(|l| {
            let (sha, why) = l.split_once(' ')?;
            (!moved(why)).then(|| sha.to_owned())
        });
        // A branch that was made anew says nothing of its commits before that.
        let (first, _) = log.stdout.lines().last()?.split_once(' ')?;
        self.is_ancestor(repo, first, start)
            .await
            .then(|| made.collect())
    }

    /// Whether `sha` has any of `own`. The lower task may have taken this one's work in: that is
    /// nobody's to drop.
    async fn holds(
        &self,
        repo: &Path,
        sha: &str,
        start: &str,
        own: &HashSet<String>,
    ) -> Result<bool, CaptainError> {
        let all = self
            .g(repo, &["rev-list", &format!("{start}..{sha}")])
            .await?;
        Ok(all.lines().any(|c| own.contains(c)))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::super::Restacked;
    use super::super::restack::tests::{Stack, stack};
    use super::Cut;
    use crate::testkit::{commit_file, create, sh_git};

    /// The lower PR gets `extra.txt`, which the upper branch takes in.
    async fn with_extra() -> (Stack, String) {
        let s = stack().await;
        let low = s.worktrees.ensure(&s.lower.id).await.unwrap();
        commit_file(Path::new(&low.path), "extra.txt", "x\n");
        let branch = s.worktrees.branch_of(&s.lower.id);
        sh_git(&s.repo, &["push", "-q", "origin", &branch]);
        sh_git(&s.upper_dir, &["merge", "-q", "--no-edit", &branch]);
        (s, branch)
    }

    async fn cut(s: &Stack, branch: &str, landed: &str) -> Option<Cut> {
        let args = ["fetch", "-q", "origin", "main"];
        sh_git(&s.repo, &args);
        let merge = (landed, "refs/remotes/origin/main");
        let cut = s.worktrees.cut_below(&s.repo, &s.upper, branch, merge);
        cut.await.unwrap()
    }

    #[tokio::test]
    async fn what_was_taken_out_below_leaves_the_upper_branch_too() {
        let (s, branch) = with_extra().await;
        let extra = sh_git(&s.repo, &["rev-parse", &branch]);
        let landed = sh_git(&s.repo, &["rev-parse", &format!("{branch}~1")]);
        // Nobody here fetched the branch without the commit before it was merged.
        sh_git(&s.hub, &["fetch", "-q"]);
        sh_git(
            &s.hub,
            &[
                "push",
                "-q",
                "-f",
                "origin",
                &format!("{landed}:refs/heads/{branch}"),
            ],
        );
        s.squash(None);
        let got = cut(&s, &branch, &landed).await.unwrap();
        assert_eq!(got.last, extra);
        assert_eq!(got.gone.len(), 1);
        let left = Some(got.last.as_str());
        let done = s.worktrees.restack(&s.repo, &s.upper, left, "main").await;
        assert_eq!(done.unwrap(), Restacked::Done);
        let own = ["diff", "--name-only", "origin/main", "HEAD"];
        assert_eq!(sh_git(&s.upper_dir, &own), "notes.txt");
    }

    #[tokio::test]
    async fn nothing_is_taken_out_when_all_of_it_landed_or_it_came_later() {
        let (s, branch) = with_extra().await;
        s.squash(None);
        let landed = sh_git(&s.repo, &["rev-parse", &branch]);
        assert_eq!(cut(&s, &branch, &landed).await, None);
        // Merged some time before the last commit was pushed.
        let landed = sh_git(&s.repo, &["rev-parse", &format!("{branch}~1")]);
        let old = ["-c", "user.name=h", "-c", "user.email=h@example.com"];
        let mut amend = std::process::Command::new("git");
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("GIT_") {
                amend.env_remove(k);
            }
        }
        let amend = amend.current_dir(&s.hub).args(old);
        let amend = amend.args(["commit", "-q", "--amend", "--no-edit"]);
        let done = amend.env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z");
        assert!(done.status().unwrap().success());
        sh_git(&s.hub, &["push", "-q", "-f", "origin", "main"]);
        assert_eq!(cut(&s, &branch, &landed).await, None);
    }

    /// Its agent took the other branch in before its first commit: git only moved the branch forward.
    #[tokio::test]
    async fn what_a_branch_was_moved_forward_to_is_not_its_own_work() {
        let s = stack().await;
        let low = s.worktrees.ensure(&s.lower.id).await.unwrap();
        commit_file(Path::new(&low.path), "extra.txt", "x\n");
        let branch = s.worktrees.branch_of(&s.lower.id);
        sh_git(&s.repo, &["push", "-q", "origin", &branch]);
        let t = create(s.worktrees.store(), json!({"title": "next"}));
        let dir = s.worktrees.ensure(&t.id).await.unwrap();
        let dir = Path::new(&dir.path);
        sh_git(dir, &["merge", "-q", "--ff-only", &branch]);
        commit_file(dir, "next.txt", "n\n");
        let landed = sh_git(&s.repo, &["rev-parse", &format!("{branch}~1")]);
        s.squash(None);
        sh_git(&s.repo, &["fetch", "-q", "origin", "main"]);
        let merge = (landed.as_str(), "refs/remotes/origin/main");
        let got = s.worktrees.cut_below(&s.repo, &t, &branch, merge).await;
        let extra = sh_git(&s.repo, &["rev-parse", &branch]);
        assert_eq!(got.unwrap().unwrap().last, extra);
        // Made anew, the branch does not say which commits are its own.
        let own = s.worktrees.branch_of(&t.id);
        let log = s.repo.join(".git/logs/refs/heads").join(&own);
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::write(&log, text.lines().last().unwrap().to_owned() + "\n").unwrap();
        let got = s.worktrees.cut_below(&s.repo, &t, &branch, merge).await;
        assert_eq!(got.unwrap(), None);
    }

    /// The upper one's finished work was gone once (LD93, `restack.rs`).
    #[tokio::test]
    async fn the_upper_ones_own_work_is_never_what_was_taken_out() {
        let (s, branch) = with_extra().await;
        let landed = sh_git(&s.repo, &["rev-parse", &branch]);
        let low = s.worktrees.ensure(&s.lower.id).await.unwrap();
        let upper = s.worktrees.branch_of(&s.upper.id);
        sh_git(Path::new(&low.path), &["merge", "-q", "--ff-only", &upper]);
        sh_git(&s.repo, &["push", "-q", "origin", &branch]);
        s.squash(None);
        assert_eq!(cut(&s, &branch, &landed).await, None);
    }
}
