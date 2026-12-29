//! What [`Worktrees`](super::Worktrees) answers with.

use captain_core::WorktreeRecord;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationMode {
    /// Subtasks are cut from their parent's branch and merged back into it (§19.3).
    #[default]
    Tree,
    /// Each subtask gets its own PR against the default branch (`worktrees/direct.rs`).
    Direct,
}

/// Why a finished subtask is not on its parent's branch yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeProblem {
    pub task_id: String,
    pub parent_id: String,
    pub branch: String,
    pub into: String,
    /// Files both sides changed, when it is a conflict.
    pub conflicts: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnsuredWorktree {
    pub path: String,
    pub branch: String,
    pub base_sha: String,
    pub created: bool,
}

/// Where a task runs (§15.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskPlace {
    Git {
        path: String,
        branch: String,
        base_sha: String,
        repo: String,
    },
    Plain {
        path: String,
        root_id: String,
    },
}

impl TaskPlace {
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Git { path, .. } | Self::Plain { path, .. } => path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirtyDir {
    pub task_id: String,
    /// For the person: an archived task's title is not in a client's store.
    pub title: String,
    pub path: String,
    pub files: Vec<String>,
    /// Some of it is commits of a submodule that are nowhere else: no commit here can hold them.
    #[serde(skip)]
    pub unpushed: bool,
}

/// What a subtree's worktrees look like before an archive or delete (§5.9 preview).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtreeWorktrees {
    /// Directories still on disk.
    pub live: Vec<WorktreeRecord>,
    /// The subtree's repository; `None` when it has no worktree.
    pub repo: Option<String>,
    /// Live worktrees with uncommitted or untracked files.
    pub dirty: Vec<DirtyDir>,
    /// Archived tasks' uncommitted work, kept by the archive; and the (repository, task) of each.
    pub saved: Vec<DirtyDir>,
    pub saved_refs: Vec<(String, String)>,
    /// Archived tasks with ignored files kept (`ignored.rs`).
    pub ignored: Vec<String>,
    /// Task branches that still exist, split by whether the default branch contains them.
    pub merged: Vec<String>,
    pub unmerged: Vec<String>,
    /// Of those, the branches in another repository than `repo`, with theirs.
    pub elsewhere: Vec<(String, String)>,
    /// The plain directory of a tree without a repository, when the subtree is that whole tree and
    /// the directory exists. Its files are the tree's only copy of the work.
    pub plain: Option<DirtyDir>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Repos {
    pub workspace: String,
    pub workspace_is_repo: bool,
    pub repos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurgeResult {
    pub target: String,
    pub error: Option<String>,
}
