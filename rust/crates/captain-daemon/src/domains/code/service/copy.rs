//! `code.copy` (1.107.0): a copy of a task's code with its whole change uncommitted, for the person to
//! read in their editor (`git/worktrees/review.rs`). It shows what `code.diff` lists. A task with
//! nothing to show, or whose copy cannot be made, gets the folder `code.dir` names: opening always
//! opens something.

use std::path::Path;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, SystemTime};

use captain_protocol::CaptainError;
use serde::Serialize;

use super::{Code, CodeDiff, DiffParams, DiffView, DirParams};
use crate::domains::git::worktrees::{Change, after_prefix};
use serde::Deserialize;

const CLEAR_EVERY: Duration = Duration::from_secs(12 * 3600);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyParams {
    pub task_id: Option<String>,
    /// The URL of a pull request, instead of a task.
    pub pr: Option<String>,
    /// With `pr`: the person's clone of its repository; else it is looked for in the workspace.
    pub repo: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CopyOut {
    pub path: String,
    /// `copy`, or `code.dir`'s kinds.
    pub kind: &'static str,
    pub task_id: Option<String>,
    pub note: Option<String>,
    /// Files changed in the copy.
    pub files: usize,
    /// Subtasks whose work is not in it yet.
    pub pending: usize,
    /// An older copy of this task that the person edited, and that stays as it is.
    pub edited: Option<String>,
}

impl Code {
    pub async fn copy(&self, p: &CopyParams) -> Result<CopyOut, CaptainError> {
        if let Some(url) = &p.pr {
            return Box::pin(self.copy_of_pr(url, p.repo.as_deref())).await;
        }
        let why = match p.task_id.as_deref() {
            Some(id) => match self.copy_of(id).await {
                Ok(Some(out)) => return Ok(out),
                Ok(None) => None,
                Err(e) => {
                    tracing::warn!(task = id, error = %e, "no review copy");
                    Some(format!(
                        "a copy with the changes could not be made: {}",
                        e.body.message
                    ))
                }
            },
            None => None,
        };
        let dir = self
            .dir(&DirParams {
                task_id: p.task_id.clone(),
            })
            .await?;
        Ok(CopyOut {
            path: dir.path,
            kind: dir.kind,
            task_id: dir.task_id,
            note: why.or(dir.note),
            files: 0,
            pending: 0,
            edited: None,
        })
    }

    /// None when the task changed nothing.
    async fn copy_of(&self, task: &str) -> Result<Option<CopyOut>, CaptainError> {
        let diff = self
            .diff(&DiffParams {
                task_id: task.to_owned(),
                path: None,
                max_bytes: None,
                whole: None,
                patches: None,
            })
            .await?;
        let (Some(base), Some(head)) = (&diff.base, &diff.head) else {
            return Ok(None);
        };
        let rec = self.store.query(|c| c.worktree_for_task(&diff.task_id))?;
        let Some(rec) = rec.filter(|_| !diff.files.is_empty()) else {
            return Ok(None);
        };
        let raw = diff.view == DiffView::Worktree;
        let tree = if raw {
            let now = self.worktrees.files_now(Path::new(&rec.path)).await;
            now.ok_or_else(|| super::not_found("it changes a submodule".into()))?
                .id
        } else {
            let tree = format!("{head}^{{tree}}");
            self.g(&rec.repo, &["rev-parse", "--verify", &tree]).await?
        };
        let base = format!("{base}^{{commit}}");
        let base = self.g(&rec.repo, &["rev-parse", "--verify", &base]).await?;
        let files = self.files_between(&rec.repo, &base, &tree).await?;
        let change = Change {
            key: diff.task_id.clone(),
            name: after_prefix(&rec.branch)
                .unwrap_or(&rec.branch)
                .replace('/', "-"),
            repo: rec.repo.into(),
            base,
            tree,
            from: raw.then(|| rec.path.into()),
        };
        let _one = self.copying.lock().await;
        let copy = self.worktrees.review_copy(&change).await?;
        Ok(Some(CopyOut {
            path: copy.path.to_string_lossy().into_owned(),
            kind: "copy",
            note: note(&diff, files),
            task_id: Some(diff.task_id),
            files,
            pending: diff.pending.len(),
            edited: copy.edited.map(|p| p.to_string_lossy().into_owned()),
        }))
    }

    pub(super) async fn files_between(
        &self,
        repo: &str,
        base: &str,
        tree: &str,
    ) -> Result<usize, CaptainError> {
        let args = ["diff-tree", "-r", "-M", "-z", "--name-only", base, tree];
        let differ = self.g(repo, &args).await?;
        Ok(differ.split('\0').filter(|f| !f.is_empty()).count())
    }

    pub(super) fn start_clearing(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        let h = tokio::spawn(async move {
            let mut every = tokio::time::interval(CLEAR_EVERY);
            loop {
                every.tick().await;
                let Some(me) = me.upgrade() else { return };
                let _one = me.copying.lock().await;
                let gone = me.worktrees.clear_copies(SystemTime::now()).await;
                if gone > 0 {
                    tracing::info!(gone, "review copies nobody opened for a week removed");
                }
            }
        });
        let mut now = self.clearing.lock().unwrap_or_else(PoisonError::into_inner);
        *now = Some(h);
    }

    pub(super) fn stop_clearing(&self) {
        let mut now = self.clearing.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(h) = now.take() {
            h.abort();
        }
    }
}

/// A merged branch can hold what others did meanwhile, which `code.diff` leaves out.
fn note(diff: &CodeDiff, files: usize) -> Option<String> {
    let others = files.saturating_sub(diff.files.len());
    (others > 0).then(|| format!("{others} of the files changed in it are not this task's work"))
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
