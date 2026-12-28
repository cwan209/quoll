//! GitHub refuses a push with a file over 100 MB in any of its commits. Known only once the work was
//! checked and pushed, that was a card for the person, about something only new commits can solve
//! (exploratory test, 12/27). So it is looked for when the task is handed over.

use std::path::Path;

use captain_protocol::CaptainError;

use super::Worktrees;
use super::remote::real_name;

/// A file of this many bytes is accepted, one more is not.
const LIMIT: u64 = 100 * 1024 * 1024;

impl Worktrees {
    /// Files (with their megabytes) in the task's commits that GitHub does not take; none for a
    /// repository that is elsewhere, and for commits that are on a remote already.
    pub async fn too_large(&self, task_id: &str) -> Result<Vec<String>, CaptainError> {
        let Some(rec) = self.live_record(task_id).await? else {
            return Ok(Vec::new());
        };
        if !self.is_at_github(Path::new(&rec.repo)).await {
            return Ok(Vec::new());
        }
        let own = self.own_work(&rec).await?;
        Ok(self
            .larger_than(Path::new(&rec.path), &own.base, LIMIT)
            .await)
    }

    pub(super) async fn is_at_github(&self, repo: &Path) -> bool {
        let Some(url) = self.push_url(repo).await else {
            return false;
        };
        real_name(&url)
            .await
            .is_some_and(|n| n.to_lowercase().starts_with("github.com/"))
    }

    async fn larger_than(&self, dir: &Path, base: &str, limit: u64) -> Vec<String> {
        let range = format!("{base}..HEAD");
        let filter = format!("--filter=blob:limit={}", limit + 1);
        let found = self
            .raw(
                dir,
                &[
                    "rev-list",
                    "--objects",
                    &filter,
                    "--filter-print-omitted",
                    &range,
                    "--not",
                    "--remotes",
                ],
            )
            .await;
        let mut out = Vec::new();
        for blob in found.stdout.lines().filter_map(|l| l.strip_prefix('~')) {
            let size = self.raw(dir, &["cat-file", "-s", blob]).await;
            let size = size.stdout.trim().parse::<u64>().unwrap_or(limit);
            let find = format!("--find-object={blob}");
            let log = ["log", "--format=", "--name-only", "-z", &find, &range];
            let log = self.raw(dir, &log).await;
            let mut names = log.stdout.split('\0').map(str::trim);
            let name = names.rfind(|n| !n.is_empty()).unwrap_or(blob);
            out.push(format!("{name} ({} MB)", size.div_ceil(1024 * 1024)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create, sh_git};

    #[tokio::test]
    async fn a_large_file_is_found_even_after_a_commit_deleted_it() {
        let f = fx();
        let id = create(&f.store, json!({"title": "t"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let dir = Path::new(&w.path);
        commit_file(dir, "at the limit.txt", &"x".repeat(1000));
        assert!(f.wt.larger_than(dir, &w.base_sha, 1000).await.is_empty());
        commit_file(dir, "a dump.sql", &"y".repeat(1001));
        sh_git(dir, &["rm", "-q", "a dump.sql"]);
        sh_git(dir, &["commit", "-q", "-m", "without it"]);
        assert_eq!(
            f.wt.larger_than(dir, &w.base_sha, 1000).await,
            ["a dump.sql (1 MB)"]
        );
        sh_git(dir, &["update-ref", "refs/remotes/origin/there", "HEAD"]);
        assert!(f.wt.larger_than(dir, &w.base_sha, 1000).await.is_empty());
    }
}
