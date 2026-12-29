//! Whether the repository of a task can be used just now: it may be on a disk that is not mounted,
//! moved for a moment, or closed to Quoll. What waited for it goes on once it is there again.

use std::path::Path;

use super::Worktrees;
use super::closed::MAY_NOT_READ;
use super::repos::{NO_REPO, NOT_THERE, REFUSED};

impl Worktrees {
    /// Whether an error, or a card that quotes it, says that the repository could not be used.
    #[must_use]
    pub fn is_about_the_repo(text: &str) -> bool {
        [REFUSED, NO_REPO, NOT_THERE, MAY_NOT_READ]
            .iter()
            .any(|says| text.contains(says))
    }

    pub async fn repo_usable(&self, task_id: &str) -> bool {
        match self.repo_for(Some(task_id)).await {
            Ok(repo) => self.is_repo(Path::new(&repo)).await,
            Err(_) => false,
        }
    }
}
