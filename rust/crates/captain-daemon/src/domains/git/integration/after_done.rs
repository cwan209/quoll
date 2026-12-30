//! Two open PRs of a tree that was finished once conflict: news from GitHub sent a subtask back, or
//! the person pushed to it. Its leader is gone, so the person was asked which PR goes first, though
//! merging one of them is the answer: the agent of the other hears of the conflict from GitHub then
//! and solves it (random walk, 12/30; Luke 12/29: conflicts of PRs are Quoll's to fix).

use captain_core::Task;
use captain_core::domains::tasks::LogParams;
use captain_protocol::CaptainError;

use super::Integration;
use crate::domains::git::send_back::logged;
use crate::domains::git::worktrees::MergeProblem;

impl Integration {
    /// Whether the merge decides about `p`, a conflict of `task`'s PR with another one of its tree,
    /// so nobody is asked.
    pub(super) fn merge_decides(
        &self,
        task: &Task,
        p: &MergeProblem,
    ) -> Result<bool, CaptainError> {
        if p.conflicts.is_empty() || self.asks.route_for(&task.id)? != "user" {
            return Ok(false);
        }
        let root = self.worktrees.root_of(&task.id)?;
        // Before that the last check waits for the answer.
        let past = self.store.query(|c| c.task_past(&root.id))?;
        let done = |t: &str| t.starts_with("intent: ") && t.ends_with(" → done");
        if !past.iter().any(|i| done(&i.text)) {
            return Ok(false);
        }
        self.close(self.conflict_cards(Some(&task.id))?, "the merge decides")?;
        let text = format!(
            "Its PR and the one of another finished subtask change the same lines ({}). Once one of the two is merged, the agent of the other solves that.",
            p.conflicts.join(", ")
        );
        if !logged(&self.store, &task.id)?.contains(&format!("note: {text}")) {
            let note = LogParams {
                id: task.id.clone(),
                kind: "note".into(),
                text,
            };
            self.store
                .command_as("system", |c, ctx| c.task_log(ctx, &note))?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use captain_core::{AskListParams, TaskIntent};
    use serde_json::json;

    use super::*;
    use crate::domains::asks::Asks;
    use crate::domains::git::worktrees::{WorktreeDeps, Worktrees};
    use crate::testkit::{FakeRuns, create, init_repo, runtime_at, set_intent, store};

    #[tokio::test]
    async fn the_order_of_two_prs_is_asked_only_until_the_tree_was_done_once() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        init_repo(&ws);
        let rt = runtime_at(&dir.path().join("home"));
        let st = store(&rt);
        rt.plug_run_control(FakeRuns::new(&st) as _).unwrap();
        let wt = Worktrees::new(WorktreeDeps {
            store: Arc::clone(&st),
            workspace: ws,
            worktrees_dir: dir.path().join("home/worktrees"),
            git_env: None,
            on_removed: None,
            integration: None,
        });
        let asks = Asks::new(Arc::clone(&rt), Arc::clone(&st));
        let integ = Integration::new(Arc::clone(&rt), Arc::clone(&st), &wt, asks);
        let root = create(&st, json!({"title": "root", "prPerSubtask": true}));
        let part = create(&st, json!({"title": "part", "parentId": root.id}));
        set_intent(&st, &part.id, TaskIntent::Done);
        let p = MergeProblem {
            task_id: part.id.clone(),
            parent_id: root.id.clone(),
            branch: wt.branch_of(&part.id),
            into: wt.branch_of(&root.id),
            conflicts: vec!["a.txt".into()],
            detail: String::new(),
        };
        let cards = || {
            let open = AskListParams {
                state: Some(captain_core::AskState::Open),
                ..AskListParams::default()
            };
            st.query(|c| c.ask_all(&open)).unwrap().len()
        };
        integ.on_problem(p.clone()).await;
        assert_eq!(cards(), 1);

        // The person's push sent the part back, and the tree with it.
        set_intent(&st, &root.id, TaskIntent::Done);
        set_intent(&st, &root.id, TaskIntent::Todo);
        integ.on_problem(p.clone()).await;
        integ.on_problem(p).await;
        assert_eq!(cards(), 0);
        let said = logged(&st, &part.id).unwrap();
        let times = said.iter().filter(|t| t.contains("change the same lines"));
        assert_eq!(times.count(), 1, "{said:?}");
    }
}
