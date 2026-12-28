//! The worktrees whose setup runs right now. An install takes minutes in a large repository and no
//! agent is there yet, so every page of the app said "Not started" for as long (exploratory HS246).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::own_lock::lock;

/// A command that sets up the worktree of task `task_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub task_id: String,
    pub command: String,
    /// When the first command of this worktree began.
    pub since: String,
}

/// By worktree: the versions of an eval have one each for the same task.
#[derive(Debug, Clone, Default)]
pub struct SettingUp(Arc<Mutex<BTreeMap<PathBuf, Setup>>>);

impl SettingUp {
    #[must_use]
    pub fn all(&self) -> Vec<Setup> {
        lock(&self.0).values().cloned().collect()
    }

    /// Notes the setup of `path`; gone again when the answer is dropped, however it ends.
    #[must_use]
    pub fn begin(&self, path: &Path, setup: Setup) -> Under {
        lock(&self.0).insert(path.to_owned(), setup);
        Under {
            all: self.clone(),
            path: path.to_owned(),
        }
    }
}

#[derive(Debug)]
pub struct Under {
    all: SettingUp,
    path: PathBuf,
}

impl Under {
    pub fn at(&self, command: &str) {
        if let Some(s) = lock(&self.all.0).get_mut(&self.path) {
            command.clone_into(&mut s.command);
        }
    }
}

impl Drop for Under {
    fn drop(&mut self) {
        lock(&self.all.0).remove(&self.path);
    }
}
