//! An install a stopped daemon did not finish. The worktree was complete by then, so the next start
//! put the agent there: beside an install still at work, or with half of the packages and no word
//! about it (exploratory test, 12/27). A note on disk says that a worktree is still being set up,
//! and by which process.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;

use tokio::sync::watch;

use super::Worktrees;
use crate::domains::proc::Output;
use crate::files::{keep, keep_json};
use crate::supervisor::proc_tree::{ProcRef, end_left, listed};

impl Worktrees {
    fn setup_file(&self, path: &Path) -> PathBuf {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.in_progress_dir().join(format!("setup-{name}"))
    }

    /// Notes that `path` is not set up yet, and the command under way.
    pub(super) fn note_setup(&self, path: &Path, by: Option<&ProcRef>) {
        let file = self.setup_file(path);
        if let Err(e) = keep_json(&file, &by, false) {
            tracing::warn!(file = %file.display(), error = %e, "a setup under way was not noted");
        }
    }

    pub(super) fn setup_done(&self, path: &Path) {
        let file = self.setup_file(path);
        if let Err(e) = keep(&file, None, false) {
            tracing::warn!(file = %file.display(), error = %e, "the note of a setup stays");
        }
    }

    /// `run`, whose process `pid` tells, noted while it is under way.
    pub(super) async fn noted(
        &self,
        path: &Path,
        mut pid: watch::Receiver<i32>,
        run: impl Future<Output = Output>,
    ) -> Output {
        let mut run = pin!(run);
        let note = async {
            pid.changed().await.ok()?;
            let now = *pid.borrow();
            listed(now).await
        };
        tokio::select! {
            out = &mut run => return out,
            found = note => self.note_setup(path, found.as_ref()),
        }
        run.await
    }

    /// Ends the install an earlier daemon left running at `path`.
    pub(super) async fn end_setup(&self, path: &Path) {
        let Ok(raw) = std::fs::read(self.setup_file(path)) else {
            return;
        };
        if let Ok(Some(left)) = serde_json::from_slice::<Option<ProcRef>>(&raw)
            && end_left(&left).await
        {
            tracing::info!(path = %path.display(), pid = left.pid, "ended an install left running");
        }
    }

    /// Sets the worktree up from the start when an earlier daemon did not get to the end of it.
    pub(super) async fn finish_setup(&self, task_id: &str, path: &str, repo: &str, base: &str) {
        let path = Path::new(path);
        if !self.setup_file(path).exists() {
            return;
        }
        self.end_setup(path).await;
        self.prepare(task_id, path, Path::new(repo), base).await;
    }
}
