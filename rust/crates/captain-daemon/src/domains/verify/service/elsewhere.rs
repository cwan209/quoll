//! What a check of a task is told of its parts in other repositories: they are not in its worktree,
//! and a check that looked for them there would fail finished work.

use std::fmt::Write as _;

use captain_core::domains::tasks::in_another_repo;
use captain_core::{Core, Task, TaskIntent, TaskNode, VerdictResult};
use captain_protocol::CaptainError;

use super::Verify;

const RULES: &str = "These parts of the task are in other repositories, each on a branch of its own that goes out there, never through this worktree. That their code is missing here is no fault. A criterion that needs both sides you check against that branch: read it with `git -C <repository> show <branch>:<file>`, change nothing there, and see that what the two agree on (a flag's name, a field) is the same on both sides. When one side has to be merged first, say which in the summary.";

/// The parts under `task` in another repository, but not what is inside one of those.
fn parts(c: &Core, task: &Task) -> Result<Vec<TaskNode>, CaptainError> {
    let nodes = c.task_nodes_around(&[&task.id])?;
    let mut out = Vec::new();
    let mut open = vec![task.id.clone()];
    while let Some(id) = open.pop() {
        let below = nodes.values().filter(|n| {
            n.task.parent_id.as_ref() == Some(&id)
                && n.task.intent != TaskIntent::Cancelled
                && n.task.archived_at.is_none()
        });
        for n in below {
            if in_another_repo(&n.task) {
                out.push(n.clone());
            } else {
                open.push(n.task.id.clone());
            }
        }
    }
    out.sort_by(|a, b| a.task.id.cmp(&b.task.id));
    Ok(out)
}

impl Verify {
    /// For the brief of `task`; empty when all of it is in one repository.
    pub(super) fn elsewhere(&self, task: &Task) -> Result<String, CaptainError> {
        self.store.query(|c| {
            let parts = parts(c, task)?;
            if parts.is_empty() {
                return Ok(String::new());
            }
            let mut text = format!("## Parts in other repositories\n\n{RULES}\n");
            for n in parts {
                let _ = write!(text, "\n- {}", n.task.title);
                match c.worktree_for_task(&n.task.id)? {
                    Some(w) => {
                        let _ = write!(text, ": repository {}, branch {}", w.repo, w.branch);
                    }
                    None => text.push_str(": nothing was changed there"),
                }
                let passed = c.verdict_list(&n.task.id)?;
                if passed.first().map(|v| v.result) == Some(VerdictResult::Pass) {
                    text.push_str(", passed its own check");
                }
            }
            Ok(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::testkit::{Harness, create, init_repo};

    #[tokio::test]
    async fn a_check_is_told_what_is_in_another_repository() {
        let h = Harness::new(true).await;
        init_repo(&h.ws.join("flags"));
        let root = create(&h.store, json!({"title": "Checkout"}));
        create(&h.store, json!({"title": "Form", "parentId": root.id}));
        let told = || h.domains.verify.elsewhere(&root).unwrap();
        assert_eq!(told(), "");
        let flag = create(
            &h.store,
            json!({"title": "Flag", "parentId": root.id, "repo": "flags"}),
        );
        create(&h.store, json!({"title": "Docs", "parentId": flag.id}));
        assert!(told().contains("\n- Flag: nothing was changed there"));
        let w = h.domains.worktrees.ensure(&flag.id).await.unwrap();
        let text = told();
        assert!(
            text.contains(&format!("flags, branch {}", w.branch)),
            "{text}"
        );
        assert!(!text.contains("Docs") && !text.contains("Form"), "{text}");
    }
}
