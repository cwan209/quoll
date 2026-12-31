//! An install a stopped daemon did not finish. The worktree was complete by then, so the next start
//! put the agent there: beside an install still at work, or with half of the packages and no word
//! about it (exploratory test, 12/27). A note on disk says that a worktree is still being set up,
//! and by which process.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::PoisonError;

use tokio::sync::watch;

use super::{EnsuredWorktree, Worktrees, lock_for};
use crate::domains::proc::Output;
use crate::files::{keep, keep_json};
use crate::supervisor::proc_tree::{ProcRef, end_left, listed};

/// `run`, whose process `pid` tells, noted in `file` while it is under way.
pub(super) async fn noted(
    file: &Path,
    mut pid: watch::Receiver<i32>,
    run: impl Future<Output = Output>,
) -> Output {
    let mut run = pin!(run);
    let look = async {
        pid.changed().await.ok()?;
        let now = *pid.borrow();
        listed(now).await
    };
    tokio::select! {
        out = &mut run => return out,
        found = look => note(file, found.as_ref()),
    }
    run.await
}

fn note(file: &Path, by: Option<&ProcRef>) {
    if let Err(e) = keep_json(file, &by, false) {
        tracing::warn!(file = %file.display(), error = %e, "a command under way was not noted");
    }
}

pub(super) fn forget_note(file: &Path) {
    if let Err(e) = keep(file, None, false) {
        tracing::warn!(file = %file.display(), error = %e, "the note of a command stays");
    }
}

/// Ends what an earlier daemon left running of the command noted in `file`, and what that started.
pub(super) async fn end_noted(file: &Path) {
    let Ok(raw) = std::fs::read(file) else {
        return;
    };
    if let Ok(Some(left)) = serde_json::from_slice::<Option<ProcRef>>(&raw)
        && end_left(&left).await
    {
        tracing::info!(file = %file.display(), pid = left.pid, "ended a command left running");
    }
}

impl Worktrees {
    fn setup_file(&self, path: &Path) -> PathBuf {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.in_progress_dir().join(format!("setup-{name}"))
    }

    /// Notes that `path` is not set up yet, and the command under way.
    pub(super) fn note_setup(&self, path: &Path, by: Option<&ProcRef>) {
        note(&self.setup_file(path), by);
    }

    pub(super) fn setup_done(&self, path: &Path) {
        forget_note(&self.setup_file(path));
    }

    /// [`noted`] for an install at `path`.
    pub(super) async fn noted(
        &self,
        path: &Path,
        pid: watch::Receiver<i32>,
        run: impl Future<Output = Output>,
    ) -> Output {
        noted(&self.setup_file(path), pid, Box::pin(run)).await
    }

    /// Ends the install an earlier daemon left running at `path`.
    pub(super) async fn end_setup(&self, path: &Path) {
        end_noted(&self.setup_file(path)).await;
    }

    /// `remove` for the worktree at `path`, where an install may be under way: it would write on while
    /// it is deleted, and one that failed beside another is tried again.
    pub(super) async fn call_off_setup<T>(
        &self,
        path: &Path,
        remove: impl Future<Output = T>,
    ) -> T {
        let going = || self.going.lock().unwrap_or_else(PoisonError::into_inner);
        going().insert(path.to_path_buf());
        self.end_setup(path).await;
        let out = remove.await;
        // One that was just being started then.
        self.end_setup(path).await;
        going().remove(path);
        out
    }

    pub(super) fn is_going(&self, path: &Path) -> bool {
        let going = self.going.lock().unwrap_or_else(PoisonError::into_inner);
        going.contains(path) || !path.exists()
    }

    pub(super) fn is_set_up(&self, path: &Path) -> bool {
        !self.setup_file(path).exists()
    }

    /// Makes the task's worktree. Whether dependencies are still to be installed there, which can take
    /// minutes: [`Self::place`] does it, or waits for it. What goes wrong is for that to say.
    pub async fn installs_first(&self, task_id: &str) -> bool {
        if self.is_plain(task_id).unwrap_or(true) {
            return false;
        }
        let Ok(made) = self.make(task_id).await else {
            return false;
        };
        let path = Path::new(&made.path);
        if self.is_set_up(path) {
            return false;
        }
        let Ok(Some(rec)) = self.record_of(task_id) else {
            return false;
        };
        let plan = self.setup_plan(Path::new(&rec.repo));
        match plan.commands {
            Some(own) => !own.is_empty(),
            None => plan.auto && !self.auto_installs(path, plan.free).await.is_empty(),
        }
    }

    /// Sets a worktree up that is new, or that an earlier daemon did not get to the end of. Who comes
    /// second waits.
    pub(super) async fn finish_setup(&self, task_id: &str, w: &EnsuredWorktree) {
        let path = Path::new(&w.path);
        if self.is_set_up(path) {
            return;
        }
        let lock = lock_for(&self.setting_up, task_id);
        let _held = lock.lock().await;
        // Done meanwhile, or the task was archived.
        if self.is_set_up(path) || self.is_going(path) {
            return;
        }
        let Ok(Some(rec)) = self.record_of(task_id) else {
            return;
        };
        self.end_setup(path).await;
        self.prepare(task_id, path, Path::new(&rec.repo), &w.base_sha)
            .await;
    }
}
