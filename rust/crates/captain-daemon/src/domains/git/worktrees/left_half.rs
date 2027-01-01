//! What a stopped worker had not committed, when its subtasks take over (`scheduler/split.rs`).
//! Left as it was, no subtask had it, and one that wrote the same file could not be merged back:
//! git refuses to write over it (exploratory test 12/29).

use std::path::Path;

use captain_protocol::CaptainError;

use super::Worktrees;
use crate::domains::git::checkout_state::half_way;

const SUBJECT: &str = "Unfinished work from before this task was split";

impl Worktrees {
    /// Commits it on the task's own branch, where its subtasks start from. Returns the files.
    /// Nothing in the middle of a merge or on another branch: that is somebody's work in hand.
    pub async fn commit_left(&self, task_id: &str) -> Result<Vec<String>, CaptainError> {
        let Some(rec) = self.record_of(task_id)? else {
            return Ok(Vec::new());
        };
        let cwd = Path::new(&rec.path);
        if rec.removed_at.is_some() || !cwd.exists() {
            return Ok(Vec::new());
        }
        let on = self.raw(cwd, &["symbolic-ref", "--short", "HEAD"]).await;
        if on.stdout.trim() != rec.branch || half_way(cwd, &self.git_options(cwd)).await.is_some() {
            return Ok(Vec::new());
        }
        let mut files = self.left_uncommitted(cwd).await?;
        // A repository of its own inside the worktree: git would keep only its commit id.
        files.retain(|f| !f.ends_with('/'));
        if files.is_empty() {
            return Ok(files);
        }
        for some in files.chunks(200) {
            let mut add = vec!["--literal-pathspecs", "add", "-A", "--sparse", "--"];
            add.extend(some.iter().map(String::as_str));
            self.g(cwd, &add).await?;
        }
        let mut commit = self.ident(cwd).await;
        commit.extend(["commit", "--quiet", "-m", SUBJECT].map(str::to_owned));
        let commit: Vec<&str> = commit.iter().map(String::as_str).collect();
        let before = self.g(cwd, &["rev-parse", "HEAD"]).await?;
        self.g(cwd, &commit).await?;
        self.sign_head(cwd, &before, "what was left").await;
        self.log_note(
            task_id,
            format!(
                "Its agent stopped before it was done, and its subtasks take over. What it had not committed is now a commit on this task's branch, so they go on from there: {}",
                files.join(", ")
            ),
        )?;
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{create, sh_git};

    #[tokio::test]
    async fn what_a_stopped_worker_left_is_in_the_subtasks_and_merges_back() {
        let f = fx();
        let a = create(&f.store, json!({"title": "a"})).id;
        let at = f.wt.ensure(&a).await.unwrap().path;
        let at = Path::new(&at);
        assert!(f.wt.commit_left(&a).await.unwrap().is_empty());
        write(at.join("[half].txt"), "half\n").unwrap();
        assert_eq!(f.wt.commit_left(&a).await.unwrap(), ["[half].txt"]);
        assert!(f.wt.dirty_files(at).await.unwrap().is_empty());

        let kid = create(&f.store, json!({"title": "a1", "parentId": a})).id;
        let kid = f.wt.ensure(&kid).await.unwrap();
        let dir = Path::new(&kid.path);
        assert_eq!(std::fs::read(dir.join("[half].txt")).unwrap(), b"half\n");
        write(dir.join("[half].txt"), "whole\n").unwrap();
        sh_git(dir, &["commit", "-qam", "whole"]);
        let merged = f.wt.merge_child(&a, at, &kid.branch).await.unwrap();
        assert!(merged.is_none());
        assert_eq!(std::fs::read(at.join("[half].txt")).unwrap(), b"whole\n");
    }

    #[tokio::test]
    async fn work_on_another_branch_is_left_alone() {
        let f = fx();
        let a = create(&f.store, json!({"title": "a"})).id;
        let at = f.wt.ensure(&a).await.unwrap().path;
        let at = Path::new(&at);
        sh_git(at, &["checkout", "-q", "-b", "mine"]);
        write(at.join("half.txt"), "half\n").unwrap();
        assert!(f.wt.commit_left(&a).await.unwrap().is_empty());
        assert_eq!(f.wt.dirty_files(at).await.unwrap(), ["half.txt"]);
    }
}
