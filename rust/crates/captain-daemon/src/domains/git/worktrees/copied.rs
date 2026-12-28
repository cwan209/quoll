//! Which of a worktree's files are copies that nobody touched since. The person's `.env` gets another
//! line, and the copy follows; one that the agent changed for its task stays as it is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::include::through_a_link;

/// The time each copy was written at, by its path in the worktree.
#[derive(Debug, Default)]
pub(super) struct Copied {
    at: Option<PathBuf>,
    files: BTreeMap<String, u64>,
}

impl Copied {
    /// Kept in git's own folder for the worktree, which goes with it.
    pub fn read(git_dir: Option<PathBuf>) -> Self {
        let at = git_dir.map(|d| d.join("quoll-copied.json"));
        let text = at.as_ref().and_then(|p| std::fs::read(p).ok());
        let files = text.and_then(|t| serde_json::from_slice(&t).ok());
        Self {
            at,
            files: files.unwrap_or_default(),
        }
    }

    /// The person changed `file` in `repo` after it was copied, and the copy is as it was.
    pub fn outdated(&self, repo: &Path, path: &Path, file: &str) -> bool {
        let Some(&copied) = self.files.get(file) else {
            return false;
        };
        !through_a_link(path, file)
            && changed(&path.join(file)) == Some(copied)
            && changed(&repo.join(file)).is_some_and(|theirs| theirs > copied)
    }

    pub fn note(&mut self, path: &Path, file: &str) {
        if let Some(at) = changed(&path.join(file)) {
            self.files.insert(file.to_owned(), at);
        }
    }

    pub fn write(&self) {
        let Some(at) = &self.at else {
            return;
        };
        let text = serde_json::to_vec(&self.files).unwrap_or_default();
        if let Err(e) = std::fs::write(at, text) {
            tracing::warn!(file = %at.display(), error = %e, "copied settings were not noted: they stay as they are");
        }
    }
}

/// Of a regular file, in nanoseconds.
fn changed(file: &Path) -> Option<u64> {
    let m = std::fs::symlink_metadata(file).ok()?;
    let at: SystemTime = m.is_file().then(|| m.modified().ok())??;
    u64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_nanos()).ok()
}
