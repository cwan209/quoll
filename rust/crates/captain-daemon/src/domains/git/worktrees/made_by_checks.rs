//! A check may write into the worktree itself: a formatter, updated snapshots, a coverage report
//! nobody ignores. That was put down to the worker as work left uncommitted: every subtask got a
//! verifier it did not need, who was told so, and the code page said the same to the person
//! (exploratory test, 12/27).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use captain_protocol::CaptainError;

use super::Worktrees;
use crate::own_lock::lock;

/// How a file was left: when it was written and its size, `None` when it was deleted.
type Left = Option<(SystemTime, u64)>;

/// By worktree and file. Forgotten when the daemon ends: then they count as the worker's again.
pub(super) type MadeByChecks = HashMap<PathBuf, BTreeMap<String, Left>>;

fn left(path: &Path, file: &str) -> Left {
    let m = path.join(file).symlink_metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Worktrees {
    /// Notes what became dirty at `path` since `before` ([`Self::left_uncommitted`]), while a check
    /// ran there.
    pub async fn note_made_by_check(&self, path: &Path, before: &[String]) {
        let Ok(now) = self.left_uncommitted(path).await else {
            return;
        };
        let made = now.into_iter().filter(|f| !before.contains(f));
        let made: Vec<(String, Left)> = made.map(|f| (f.clone(), left(path, &f))).collect();
        if !made.is_empty() {
            let mut all = lock(&self.made_by_checks);
            all.entry(path.to_owned()).or_default().extend(made);
        }
    }

    /// [`Self::dirty_files`] without those that only a check wrote.
    pub async fn left_uncommitted(&self, path: &Path) -> Result<Vec<String>, CaptainError> {
        Ok(self.by_whom(path).await?.0)
    }

    /// The uncommitted files that a check wrote and nobody changed since.
    pub async fn made_by_checks(&self, path: &Path) -> Result<Vec<String>, CaptainError> {
        Ok(self.by_whom(path).await?.1)
    }

    async fn by_whom(&self, path: &Path) -> Result<(Vec<String>, Vec<String>), CaptainError> {
        let dirty = self.dirty_files(path).await?;
        let made = lock(&self.made_by_checks).get(path).cloned();
        let made = made.unwrap_or_default();
        Ok(dirty
            .into_iter()
            .partition(|f| made.get(f).is_none_or(|was| *was != left(path, f))))
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{remove_file, write};

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create};

    #[tokio::test]
    async fn what_a_check_wrote_is_not_the_workers_until_they_change_it() {
        let f = fx();
        commit_file(&f.tmp.path().join("ws"), "gone.txt", "x\n");
        let id = create(&f.store, json!({"title": "t"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let p = Path::new(&w.path);
        write(p.join("forgotten.txt"), "by the worker").unwrap();

        let before = f.wt.left_uncommitted(p).await.unwrap();
        write(p.join("report.html"), "1").unwrap();
        write(p.join("forgotten.txt"), "formatted").unwrap();
        remove_file(p.join("gone.txt")).unwrap();
        f.wt.note_made_by_check(p, &before).await;
        assert_eq!(f.wt.left_uncommitted(p).await.unwrap(), ["forgotten.txt"]);
        let made = f.wt.made_by_checks(p).await.unwrap();
        assert_eq!(made, ["gone.txt", "report.html"]);

        // The next check writes it again.
        let before = f.wt.left_uncommitted(p).await.unwrap();
        write(p.join("report.html"), "two").unwrap();
        f.wt.note_made_by_check(p, &before).await;
        assert_eq!(f.wt.left_uncommitted(p).await.unwrap(), ["forgotten.txt"]);

        write(p.join("report.html"), "by the worker").unwrap();
        let left = f.wt.left_uncommitted(p).await.unwrap();
        assert_eq!(left, ["forgotten.txt", "report.html"]);
        assert_eq!(f.wt.dirty_files(p).await.unwrap().len(), 3);
    }
}
