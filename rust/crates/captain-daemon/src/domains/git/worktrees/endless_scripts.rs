//! Install scripts that never end: one that downloads through a firewall which drops what it does not
//! know, or starts a server. The whole install was ended after ten minutes, its fallback without
//! scripts with it, and the agent began among half of the packages; every further worktree waited
//! the same ten minutes (exploratory test, 12/28).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// So long a repository's worktrees are set up without its scripts: by then the person may have
/// mended them, or be in another network.
const REMEMBERED: Duration = Duration::from_secs(3600);

#[derive(Debug, Default)]
pub(super) struct EndlessScripts(Mutex<HashMap<PathBuf, Instant>>);

impl EndlessScripts {
    pub fn note(&self, repo: &Path) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(repo.to_owned(), Instant::now());
    }

    pub fn in_repo(&self, repo: &Path) -> bool {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(repo).is_some_and(|at| at.elapsed() < REMEMBERED)
    }
}
