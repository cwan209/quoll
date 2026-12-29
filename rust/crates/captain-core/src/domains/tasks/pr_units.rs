//! Which tasks go out as their own PR (`Task.pr_per_subtask`). With the flag on the top-level task
//! each of its subtasks does. A plan in layers has its PRs one layer further down: a subtask that
//! carries the flag too is a part, which only groups, and each of its subtasks has a PR instead.
//! A subtask in another repository than its tree has its own PR whatever the flags say.

use std::collections::HashMap;

use crate::model::Task;
use crate::{Core, Result};

/// `task` is a subtask that names a repository, which is another one than its tree's.
#[must_use]
pub fn in_another_repo(task: &Task) -> bool {
    task.parent_id.is_some() && task.repo.is_some()
}

/// The work of `task` reaches the default branch by its own branch, also where there are no PRs.
#[must_use]
pub fn lands_alone(task: &Task) -> bool {
    task.parent_id.is_none() || in_another_repo(task)
}

impl Core {
    /// `task` has a PR of its own.
    pub fn is_pr_unit(&self, task: &Task) -> Result<bool> {
        if in_another_repo(task) {
            return Ok(true);
        }
        if !self.splits_prs_above(task)? {
            return Ok(false);
        }
        Ok(!self.is_pr_part(task)?)
    }

    /// `task` is a subtask that groups others with PRs of their own. The flag alone does not make
    /// it one: without a subtask it does the work itself, which would go out nowhere.
    pub fn is_pr_part(&self, task: &Task) -> Result<bool> {
        if task.pr_per_subtask != Some(true) || !self.splits_prs_above(task)? {
            return Ok(false);
        }
        Ok(self
            .task_nodes()?
            .values()
            .any(|n| n.task.parent_id.as_deref() == Some(&task.id)))
    }

    /// Every task above `task` has the flag.
    fn splits_prs_above(&self, task: &Task) -> Result<bool> {
        let mut at = task.parent_id.clone();
        let below = at.is_some();
        while let Some(id) = at {
            let above = self.task_row(&id)?;
            if above.pr_per_subtask != Some(true) {
                return Ok(false);
            }
            at = above.parent_id;
        }
        Ok(below)
    }

    /// The tasks with their own PR at or under `id`, in the order of their ids. A task inside one
    /// of them stands for that one.
    pub fn pr_units_of(&self, id: &str) -> Result<Vec<Task>> {
        let nodes = self.task_nodes()?;
        let mut kids: HashMap<&str, Vec<&Task>> = HashMap::new();
        for n in nodes.values() {
            if let Some(p) = &n.task.parent_id {
                kids.entry(p).or_default().push(&n.task);
            }
        }
        if let Some(over) = self.pr_unit_over(id)? {
            return Ok(vec![over]);
        }
        let mut left = vec![self.task_row(id)?];
        let mut units = Vec::new();
        while let Some(t) = left.pop() {
            for kid in kids.get(t.id.as_str()).into_iter().flatten() {
                if self.is_pr_unit(kid)? {
                    units.push((*kid).clone());
                }
                // One in another repository can be anywhere, inside another unit too.
                left.push((*kid).clone());
            }
        }
        units.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(units)
    }

    /// The task with its own PR that `id` is, or is inside of.
    fn pr_unit_over(&self, id: &str) -> Result<Option<Task>> {
        let mut at = Some(id.to_owned());
        while let Some(id) = at {
            let t = self.task_row(&id)?;
            if self.is_pr_unit(&t)? {
                return Ok(Some(t));
            }
            at = t.parent_id;
        }
        Ok(None)
    }

    /// The PRs that bring the work of `id` itself, by the ids of their tasks: empty when it goes
    /// out with its tree. What is under it in another repository is no work of its own.
    pub fn goes_out_in(&self, id: &str) -> Result<Vec<String>> {
        if let Some(over) = self.pr_unit_over(id)? {
            return Ok(vec![over.id]);
        }
        let units = self.pr_units_of(id)?.into_iter();
        Ok(units
            .filter(|u| !in_another_repo(u))
            .map(|u| u.id)
            .collect())
    }
}
