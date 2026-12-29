//! A finished subtask moved out of its tree is a task of its own, or one with its own PR: nothing
//! takes its work along any more. It showed done with the work on its branch only, and nobody was
//! told; when the tree it left was cancelled, the work was gone from sight (exploratory 12/23). The
//! move does not say to deliver it, so the person gets the card that offers to.

use std::path::Path;

use captain_core::domains::tasks::in_another_repo;
use captain_core::{Event, ReadEventsParams, Task};
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::borrowed::parents_before;
use crate::events::Committed;

/// Tasks that got another parent.
pub(super) fn moved(batch: &Committed) -> Vec<String> {
    batch
        .0
        .iter()
        .filter(|e| e.json.get("type").and_then(|v| v.as_str()) == Some("task.moved"))
        .filter_map(|e| {
            let from = e.json.pointer("/payload/before/parentId")?.as_str()?;
            let to = e.json.pointer("/payload/after/parentId");
            // Put elsewhere in the same list is a move too.
            (to.and_then(|v| v.as_str()) != Some(from)).then(|| e.entity_id.clone())
        })
        .collect()
}

impl ShipTrees {
    pub(super) async fn moved_out(&self, id: &str) -> Result<(), CaptainError> {
        let Some((task, repo, _)) = self.finished_tree(id)? else {
            return self.kept_back(id).await;
        };
        // It has a PR, or landed, or the person was told about it.
        if self.heard_of(&task)? {
            return Ok(());
        }
        self.offer(&task, &repo).await
    }

    /// Whether `task` was finished as a part of a tree and taken out of it afterwards. It passed its
    /// check, and still only the person says that it goes out: a daemon that comes to its "done"
    /// after the move, or finds it back from the archive, opened its PR without a word (12/29).
    pub(super) fn left_its_tree(&self, task: &Task) -> Result<bool, CaptainError> {
        // That one always goes out by itself.
        if in_another_repo(task) {
            return Ok(false);
        }
        let p = ReadEventsParams {
            limit: Some(i64::MAX),
            entity: Some("task".into()),
            entity_id: Some(task.id.clone()),
            ..ReadEventsParams::default()
        };
        let events = self.store.query(|c| c.read_events(&p))?;
        let after = |e: &'_ Event, key: &str| Some(e.payload.get("after")?.get(key)?.clone());
        let left = events
            .iter()
            .rev()
            // What came before it was last done was part of the work.
            .take_while(|e| e.kind != "task.updated" || after(e, "intent").is_none())
            .filter(|e| e.kind == "task.moved")
            .find_map(|e| {
                let from = e.payload.get("before")?.get("parentId")?.as_str()?;
                (after(e, "parentId")?.as_str() != Some(from)).then_some(from)
            });
        let Some(left) = left else {
            return Ok(false);
        };
        // There it had a PR of its own already. Deleted since, that tree is not known any more.
        let own_pr = self
            .store
            .query(|c| c.task_row(left))
            .is_ok_and(|old| old.pr_per_subtask == Some(true));
        Ok(!own_pr)
    }

    /// A tree `task` was moved out of was finished with its work inside, and delivers it.
    pub(super) async fn went_with_old_tree(
        &self,
        task: &Task,
        repo: &Path,
    ) -> Result<bool, CaptainError> {
        let tip = format!("refs/heads/{}", self.worktrees.branch_of(&task.id));
        for from in self.store.query(|c| parents_before(c, &task.id))? {
            // The one it was under, or one further up that has that one's work.
            let mut at = Some(from);
            while let Some(id) = at {
                // Deleted since, perhaps.
                let Ok(old) = self.store.query(|c| c.task_row(&id)) else {
                    break;
                };
                let into = format!("refs/heads/{}", self.worktrees.branch_of(&id));
                if old.pr_per_subtask != Some(true)
                    && self.finished_tree(&id)?.is_some()
                    && self.worktrees.is_ancestor(repo, &tip, &into).await
                {
                    return Ok(true);
                }
                at = old.parent_id;
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use captain_core::domains::tasks::{IdParams, MoveParams};
    use captain_core::{Task, TaskIntent};
    use captain_protocol::AskReason;

    use super::super::landing::tests::Setup;
    use crate::testkit::{commit_file, create, set_intent, sh_git};
    use serde_json::json;
    use std::collections::HashSet;
    use std::path::Path;

    fn move_out(s: &Setup, kid: &Task) {
        move_to(s, kid, None);
    }

    fn move_to(s: &Setup, kid: &Task, parent: Option<&Task>) {
        let version = s.st.query(|c| c.task_row(&kid.id)).unwrap().version;
        let p = MoveParams {
            id: kid.id.clone(),
            new_parent_id: parent.map(|p| p.id.clone()),
            before: None,
            expect_version: version,
        };
        s.st.command_as("user", |c, ctx| c.task_move(ctx, &p))
            .unwrap();
    }

    /// A checked task moved out of `from`, which has its work when `merged`.
    async fn out_of(s: &Setup, from: TaskIntent, merged: bool) -> (Task, Task) {
        let old = create(&s.st, json!({"title": "old"}));
        let kid = create(&s.st, json!({"title": "kid", "parentId": old.id}));
        let dir = s.wt.ensure(&kid.id).await.unwrap().path;
        commit_file(Path::new(&dir), "kid.txt", "k\n");
        let dir = s.wt.ensure(&old.id).await.unwrap().path;
        if merged {
            let kid = s.wt.branch_of(&kid.id);
            let merge = ["merge", "-q", "--no-ff", "--no-edit", &kid];
            sh_git(Path::new(&dir), &merge);
        }
        s.passed(&kid);
        set_intent(&s.st, &old.id, from);
        move_out(s, &kid);
        s.ship.moved_out(&kid.id).await.unwrap();
        (old, kid)
    }

    #[tokio::test]
    async fn the_person_is_asked_about_work_taken_out_of_an_unfinished_tree() {
        for from in [TaskIntent::Todo, TaskIntent::Cancelled] {
            let s = Setup::new();
            out_of(&s, from, true).await;
            assert_eq!(s.asks().len(), 1);
            assert!(!s.ws.join("kid.txt").exists());
            s.answer("Merge it").await;
            assert_eq!(s.on_main("kid.txt"), "k");
        }
    }

    #[tokio::test]
    async fn its_passed_check_does_not_send_it_out_after_the_move() {
        let s = Setup::new();
        let (_, kid) = out_of(&s, TaskIntent::Todo, true).await;
        // The daemon comes to its "done" only now.
        s.ship.ship(&kid.id).await.unwrap();
        assert_eq!(s.open_cards().len(), 1);
        // Put away with its card, and back.
        let p = IdParams::new(kid.id.clone());
        s.st.command_as("user", |c, ctx| c.task_archive(ctx, &p))
            .unwrap();
        s.st.command_as("user", |c, ctx| c.task_unarchive(ctx, &p))
            .unwrap();
        s.ship.restored(&kid.id).await.unwrap();
        assert_eq!(s.open_cards().len(), 1);
        assert!(!s.ws.join("kid.txt").exists());
        s.answer("Merge it").await;
        assert_eq!(s.on_main("kid.txt"), "k");
    }

    #[tokio::test]
    async fn put_into_a_tree_again_its_card_goes_and_comes_back_when_it_leaves() {
        let s = Setup::new();
        let (old, kid) = out_of(&s, TaskIntent::Todo, true).await;
        let archive = IdParams::new(kid.id.clone());
        for put_away in [false, true] {
            move_to(&s, &kid, Some(&old));
            if put_away {
                s.st.command_as("user", |c, ctx| c.task_archive(ctx, &archive))
                    .unwrap();
                s.st.command_as("user", |c, ctx| c.task_unarchive(ctx, &archive))
                    .unwrap();
                s.ship.restored(&kid.id).await.unwrap();
            } else {
                s.ship.close_settled_cards().await.unwrap();
            }
            assert!(s.open_cards().is_empty(), "{:?}", s.open_cards());
            move_out(&s, &kid);
            s.ship.moved_out(&kid.id).await.unwrap();
            assert_eq!(s.open_cards().len(), 1, "put away: {put_away}");
        }
        s.answer("Merge it").await;
        assert_eq!(s.on_main("kid.txt"), "k");
    }

    #[tokio::test]
    async fn moved_as_the_daemon_stopped_it_is_offered_by_the_next() {
        let s = Setup::new();
        let old = create(&s.st, json!({"title": "old"}));
        let kid = create(&s.st, json!({"title": "kid", "parentId": old.id}));
        let dir = s.wt.ensure(&kid.id).await.unwrap().path;
        commit_file(Path::new(&dir), "kid.txt", "k\n");
        s.passed(&kid);
        move_out(&s, &kid);
        for _ in 0..2 {
            let next = s.next_daemon();
            let done = next.finished_before(&HashSet::new());
            next.finish_shipping(HashSet::new(), done).await;
        }
        let cards = s.open_cards();
        assert_eq!(cards.len(), 1, "{cards:?}");
        assert_eq!(cards[0].options, ["Merge it"]);
    }

    #[tokio::test]
    async fn finished_once_more_it_has_one_card_about_what_is_in_the_way() {
        let s = Setup::new();
        let (_, kid) = out_of(&s, TaskIntent::Todo, true).await;
        std::fs::write(s.ws.join("kid.txt"), "mine\n").unwrap();
        set_intent(&s.st, &kid.id, TaskIntent::Todo);
        s.pass(&kid).await;
        let cards = s.open_cards();
        assert_eq!(cards.len(), 1, "{cards:?}");
        assert!(cards[0].is_for(AskReason::WorkNotDelivered));
    }

    #[tokio::test]
    async fn done_again_after_the_move_it_goes_out_like_any_task() {
        let s = Setup::new();
        let (_, kid) = out_of(&s, TaskIntent::Todo, true).await;
        set_intent(&s.st, &kid.id, TaskIntent::Todo);
        s.pass(&kid).await;
        assert_eq!(s.on_main("kid.txt"), "k");
    }

    #[tokio::test]
    async fn a_finished_tree_delivers_what_it_has() {
        let s = Setup::new();
        out_of(&s, TaskIntent::Done, true).await;
        assert!(s.asks().is_empty(), "{:?}", s.asks());
        let s = Setup::new();
        out_of(&s, TaskIntent::Done, false).await;
        assert_eq!(s.asks().len(), 1);
    }

    #[tokio::test]
    async fn the_card_goes_once_the_old_tree_delivers_it_after_all() {
        let s = Setup::new();
        let (old, kid) = out_of(&s, TaskIntent::Todo, true).await;
        s.ship.close_settled_cards().await.unwrap();
        assert_eq!(s.open_cards().len(), 1);
        set_intent(&s.st, &old.id, TaskIntent::Done);
        s.ship.close_settled_cards().await.unwrap();
        assert!(s.open_cards().is_empty(), "{}", kid.id);
    }

    #[tokio::test]
    async fn a_tree_further_up_delivers_it_too() {
        let s = Setup::new();
        let (mid, kid) = out_of(&s, TaskIntent::Done, true).await;
        let top = create(&s.st, json!({"title": "top"}));
        let dir = s.wt.ensure(&top.id).await.unwrap().path;
        let branch = s.wt.branch_of(&mid.id);
        let merge = ["merge", "-q", "--no-ff", "--no-edit", &branch];
        sh_git(Path::new(&dir), &merge);
        let version = s.st.query(|c| c.task_row(&mid.id)).unwrap().version;
        let p = MoveParams {
            id: mid.id,
            new_parent_id: Some(top.id.clone()),
            before: None,
            expect_version: version,
        };
        s.st.command_as("user", |c, ctx| c.task_move(ctx, &p))
            .unwrap();
        let went = s.ship.went_with_old_tree(&kid, &s.ws);
        assert!(!went.await.unwrap(), "the top is not finished");
        set_intent(&s.st, &top.id, TaskIntent::Done);
        assert!(s.ship.went_with_old_tree(&kid, &s.ws).await.unwrap());
    }

    #[test]
    fn a_new_place_in_the_same_list_is_not_a_move_out() {
        let s = Setup::new();
        let top = create(&s.st, json!({"title": "top"}));
        let kid = create(&s.st, json!({"title": "kid", "parentId": top.id}));
        let _other = create(&s.st, json!({"title": "other", "parentId": top.id}));
        let head = s.st.query(captain_core::Core::last_seq).unwrap();
        let go = |to: Option<String>, version| {
            let p = MoveParams {
                id: kid.id.clone(),
                new_parent_id: to,
                before: None,
                expect_version: version,
            };
            s.st.command_as("user", |c, ctx| c.task_move(ctx, &p))
                .unwrap();
        };
        go(Some(top.id), kid.version);
        go(None, kid.version + 1);
        let events = crate::domains::heard::since(&s.st, u64::try_from(head).unwrap(), "task");
        assert_eq!(
            super::moved(&events.unwrap()),
            std::slice::from_ref(&kid.id)
        );
    }
}
