//! Where a task works. A tree has one repository, its top-level task's; a subtask can name another
//! one (Luke 12/29: a feature flag lives in a second repository, and the change that needs it had
//! to be a tree of its own). Such a subtask keeps its branch and its PR to itself, like one of a
//! tree with a PR per subtask, and what is under it works where it does.

use rusqlite::Connection;

use crate::Result;
use crate::domains::tasks::rows::load_task;
use crate::error::{ErrorExt, validation};
use crate::model::Task;

/// A tree's repository (§15.1), the workspace, or no repository at all (§15.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TreeRepo {
    NoRepo,
    Workspace,
    Repo(String),
}

pub(super) fn root_of(conn: &Connection, task: &Task) -> Result<Task> {
    let mut at = task.clone();
    while let Some(p) = at.parent_id.clone() {
        at = load_task(conn, &p)?;
    }
    Ok(at)
}

/// Where `task` works: the nearest repository named on it or above it.
pub(super) fn tree_repo(conn: &Connection, task: &Task) -> Result<TreeRepo> {
    let mut at = task.clone();
    while at.repo.is_none()
        && let Some(p) = at.parent_id.clone()
    {
        at = load_task(conn, &p)?;
    }
    Ok(if at.no_repo {
        TreeRepo::NoRepo
    } else {
        at.repo.map_or(TreeRepo::Workspace, TreeRepo::Repo)
    })
}

fn same_repo(a: &str, b: &str) -> bool {
    let norm = |r: &str| {
        r.strip_prefix("./")
            .unwrap_or(r)
            .trim_end_matches('/')
            .to_owned()
    };
    norm(a) == norm(b)
}

/// The `repo` a subtask of `parent` keeps when it was given these; `None` where it works in its
/// tree's. Repeating the tree's own choice is harmless (Captain passed --no-repo / the tree's
/// --repo to subtasks, 12/17).
pub(super) fn own_repo_under(
    conn: &Connection,
    parent: &Task,
    repo: Option<&str>,
    no_repo: Option<bool>,
) -> Result<Option<String>> {
    let tree = tree_repo(conn, parent)?;
    let hint = "run the same command without them";
    if tree == TreeRepo::NoRepo {
        return match (repo, no_repo) {
            (None, None | Some(true)) => Ok(None),
            _ => Err(validation(
                "this tree works in no repository, and so do its subtasks; leave --repo off, or make a top-level task for work in a repository",
            )
            .hint(hint)),
        };
    }
    if no_repo == Some(true) {
        return Err(validation(
            "this tree works in a repository, and so do its subtasks; leave --no-repo off, or make a top-level task for work in none",
        )
        .hint(hint));
    }
    let repo = repo.filter(|r| !matches!(&tree, TreeRepo::Repo(t) if same_repo(r, t)));
    Ok(repo.map(str::to_owned))
}

/// The repository `task` takes along when it goes under another tree: one that stood for itself
/// keeps its branch and PR there. A subtask cut from its old tree's branch does not.
pub(super) fn keeps_repo(task: &Task, from: &TreeRepo, to: &TreeRepo) -> Option<String> {
    let alone = task.parent_id.is_none() || task.repo.is_some();
    match (from, to) {
        (TreeRepo::Repo(r), TreeRepo::Workspace) if alone => Some(r.clone()),
        (TreeRepo::Repo(r), TreeRepo::Repo(t)) if alone && !same_repo(r, t) => Some(r.clone()),
        _ => None,
    }
}

/// With a repository of its own it is one PR.
pub(super) fn refuse_part_with_own_repo(task: &Task) -> Result<()> {
    if task.pr_per_subtask != Some(true) {
        return Ok(());
    }
    Err(validation(
        "a subtask in another repository goes out as one PR; one with a PR per subtask stays a top-level task",
    ))
}
