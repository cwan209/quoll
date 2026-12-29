//! Subtasks in another repository than the task above them. Their commits are looked for there: in
//! the repository of the tree git did not know them, and the page of the whole task showed nothing
//! but that error (random plans in two repositories, 12/29).

use std::fs::canonicalize;
use std::path::Path;

use captain_core::TaskIntent;
use captain_core::domains::worktrees::WorktreeRecord;
use captain_protocol::CaptainError;

use super::{Code, CodeDiff, DiffView, Pending};

pub(super) fn is_same(a: &str, b: &str) -> bool {
    a == b || matches!((canonicalize(a), canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

impl Code {
    /// Names those with work that is not on the default branch of their repository yet. Their files
    /// are not the tree's, so they overlap with none.
    pub(super) async fn add_elsewhere(
        &self,
        out: &mut CodeDiff,
        elsewhere: &[WorktreeRecord],
    ) -> Result<(), CaptainError> {
        for child in elsewhere {
            let task = self.store.query(|c| c.task_row(&child.task_id))?;
            if task.intent == TaskIntent::Cancelled {
                continue;
            }
            // Its repository may be away for now, and the rest is there to be seen.
            let own = match self.compute(&child.repo, &task.id, false).await {
                Ok(own) => own,
                Err(e) => {
                    tracing::warn!(task = task.id, error = %e, "no diff of a subtask in another repository");
                    continue;
                }
            };
            if matches!(own.view, DiffView::None | DiffView::Merged)
                || task.intent == TaskIntent::Done
                    && self
                        .worktrees
                        .is_on_default(Path::new(&child.repo), &task.id)
                        .await
            {
                continue;
            }
            out.truncated |= own.cut;
            out.pending.push(Pending {
                task_id: task.id,
                title: task.title,
                view: own.view,
                files: own.files,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use captain_core::TaskIntent;
    use captain_core::domains::worktrees::MergedParams;
    use serde_json::json;

    use crate::testkit::{Harness, commit_file, create, init_repo, set_intent, sh_git, waits_for};

    #[tokio::test]
    async fn a_subtask_in_another_repository_does_not_break_the_page_of_its_tree() {
        let h = Harness::new(true).await;
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        init_repo(&other);
        let root = create(&h.store, json!({"title": "root"})).id;
        let here = create(&h.store, json!({"title": "form", "parentId": root})).id;
        let there = json!({"title": "flag", "parentId": root, "repo": other.display().to_string()});
        let there = create(&h.store, there).id;
        for (id, file) in [(&here, "form.txt"), (&there, "flag.txt")] {
            let w = h.domains.worktrees.ensure(id).await.unwrap();
            commit_file(Path::new(&w.path), file, "x\n");
            h.domains.worktrees.scan_commits(id, None).await.unwrap();
            set_intent(&h.store, id, TaskIntent::Done);
        }
        h.domains.worktrees.integrate(&root).await.unwrap();
        let d = h.ok("code.diff", json!({"taskId": root})).await;
        assert_eq!(d["files"][0]["path"], "form.txt", "{d}");
        assert_eq!(d["pending"][0]["title"], "flag", "{d}");
        assert_eq!(d["pending"][0]["files"][0]["path"], "flag.txt", "{d}");

        // Its pull request was squashed: the same work under a commit of its own.
        let branch = h.domains.worktrees.branch_of(&there);
        sh_git(&other, &["merge", "-q", "--squash", &branch]);
        sh_git(&other, &["commit", "-q", "-m", "flag (#1)"]);
        let d = h.ok("code.diff", json!({"taskId": root})).await;
        assert_eq!(d["pending"], json!([]), "{d}");
        sh_git(&other, &["reset", "-q", "--hard", "HEAD~1"]);

        // By a merge commit that this repository does not know.
        sh_git(&other, &["merge", "-q", "--no-ff", "--no-edit", &branch]);
        let p = MergedParams {
            task_id: there.clone(),
            merged_sha: sh_git(&other, &["rev-parse", "HEAD"]),
        };
        h.store
            .command_as("system", |c, ctx| c.worktree_merged(ctx, &p))
            .unwrap();
        let d = h.ok("code.diff", json!({"taskId": root})).await;
        assert_eq!(d["files"][0]["path"], "form.txt", "{d}");
        assert_eq!(d["pending"], json!([]), "{d}");
    }
    /// It waits for one part of another subtask there, and is cut from that subtask's branch.
    #[tokio::test]
    async fn one_cut_from_a_subtask_with_parts_shows_only_its_own() {
        let h = Harness::new(true).await;
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        init_repo(&other);
        let repo = other.display().to_string();
        let root = create(&h.store, json!({"title": "root"})).id;
        let api = json!({"title": "api", "parentId": root, "repo": repo});
        let api = create(&h.store, api).id;
        let one = create(&h.store, json!({"title": "one", "parentId": api})).id;
        let two = create(&h.store, json!({"title": "two", "parentId": api})).id;
        let flag = json!({"title": "flag", "parentId": root, "repo": repo});
        let flag = create(&h.store, flag).id;
        waits_for(&h.store, &flag, &one);
        for (id, file) in [(&one, "1.txt"), (&two, "2.txt"), (&flag, "flag.txt")] {
            let w = h.domains.worktrees.ensure(id).await.unwrap();
            commit_file(Path::new(&w.path), file, "x\n");
            h.domains.worktrees.scan_commits(id, None).await.unwrap();
            set_intent(&h.store, id, TaskIntent::Done);
            h.domains.worktrees.integrate(&api).await.unwrap();
        }
        let d = h.ok("code.diff", json!({"taskId": flag})).await;
        assert_eq!(d["files"].as_array().unwrap().len(), 1, "{d}");
        assert_eq!(d["files"][0]["path"], "flag.txt", "{d}");
    }
}
