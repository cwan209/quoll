//! One look at origin for all tasks of a scheduler pass. Each start fetched the default branch, one
//! after the other: with a fetch of 6 s the third of three separate tasks began after 22 s, and
//! without a network each cost the whole time a fetch may take (exploratory test, 12/28).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::Worktrees;
use crate::domains::proc::Output;

/// A new task waits this long for origin at most, then starts from what is here.
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

type Looks = Mutex<HashMap<(PathBuf, String), Output>>;

tokio::task_local! {
    static LOOKS: Looks;
}

/// Within `work`, origin is asked once for the same branch, also when it did not answer. For work on
/// what was known before it began: a task approved, or a merge heard of, later needs a look of its own.
pub async fn looking_once<T>(work: impl Future<Output = T>) -> T {
    LOOKS.scope(Looks::default(), work).await
}

fn looks<T>(f: impl FnOnce(&mut HashMap<(PathBuf, String), Output>) -> T) -> Option<T> {
    LOOKS
        .try_with(|l| f(&mut l.lock().unwrap_or_else(PoisonError::into_inner)))
        .ok()
}

impl Worktrees {
    /// Fetches the default branch `name` into `onto`, for work about to start.
    pub(super) async fn look_at_origin(&self, repo: &Path, name: &str, onto: &str) -> Output {
        let spec = format!("+refs/heads/{name}:{onto}");
        let key = (repo.to_path_buf(), spec);
        if let Some(Some(known)) = looks(|l| l.get(&key).cloned()) {
            return known;
        }
        let got = self.fetch(repo, &key.1, Some(FETCH_TIMEOUT)).await;
        looks(|l| l.insert(key, got.clone()));
        got
    }
}
