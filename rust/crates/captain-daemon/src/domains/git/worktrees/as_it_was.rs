//! A copy of the repository as a task found it, for one look at how things were before its work.

use std::path::{Path, PathBuf};

use captain_protocol::{CaptainError, ErrorCode};

use super::Worktrees;
use super::pin::check_registered;

/// Named as a trial's variant that no trial has (theirs count from 1), and unfinished for as long as
/// it is there: what a stopped daemon left of it goes at the next start.
fn name(task_id: &str) -> String {
    format!("{task_id}-try-0")
}

impl Worktrees {
    /// The task's repository at `sha`, set up like a task's worktree. To be given back with
    /// [`Self::drop_copy`], also when this fails or is not waited for.
    pub async fn copy_at(&self, task_id: &str, sha: &str) -> Result<PathBuf, CaptainError> {
        let repo = self.repo_of(task_id).await?;
        let (repo, at) = (Path::new(&repo), self.path_for(&name(task_id)));
        let path = Path::new(&at);
        self.make_room(repo, path).await?;
        self.add_worktree(repo, path, &["--detach", &at, sha])
            .await?;
        check_registered(path, repo).map_err(|e| CaptainError::new(ErrorCode::Conflict, e))?;
        self.prepare(task_id, path, repo, sha).await;
        Ok(path.to_path_buf())
    }

    pub async fn drop_copy(&self, task_id: &str) {
        let name = name(task_id);
        let at = self.path_for(&name);
        let gone = async {
            let repo = self.repo_of(task_id).await?;
            let branch = format!("quoll/{name}");
            self.clear_variant(Path::new(&repo), Path::new(&at), &branch)
                .await
        };
        if let Err(e) = gone.await {
            tracing::warn!(path = at, error = %e, "a copy made for a check was not removed yet");
        }
    }

    async fn repo_of(&self, task_id: &str) -> Result<String, CaptainError> {
        match self.record_of(task_id)? {
            Some(rec) => Ok(rec.repo),
            None => self.repo_for(Some(task_id)).await,
        }
    }

    /// The files `dir` has otherwise than `base`; `None` when git could not say.
    pub async fn differs_in(&self, dir: &Path, base: &str) -> Option<Vec<String>> {
        let out = self.raw(dir, &["diff", "--name-only", "-z", base]).await;
        let files = out.stdout.split('\0').filter(|f| !f.is_empty());
        (out.code == 0).then(|| files.map(str::to_owned).collect())
    }
}
