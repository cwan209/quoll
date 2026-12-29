//! One delivery of a task at a time. A task changed and done again while its last commits were still
//! going out was passed over: the new ones reached neither the PR nor a card (random test, 12/29).
//! A big push or a slow GitHub makes that long. Now it waits, and goes out after. So does a task whose
//! card the person answered while the delivery that raised it was still at its end.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::ShipTrees;
use crate::domains::git::cmd::git;

const LOOK_EVERY: Duration = Duration::from_millis(200);

/// Which tasks have a delivery that waits, and where a branch was when the last one began.
#[derive(Debug, Default)]
pub(super) struct Turns {
    next: Mutex<HashSet<String>>,
    from: Mutex<HashMap<String, String>>,
    /// The person said to deliver these: nothing new on the branch is no reason not to.
    told: Mutex<HashSet<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ShipTrees {
    /// Whether another delivery of the task waits for this one. The next daemon has to know of it.
    pub(super) fn has_next(&self, id: &str) -> bool {
        lock(&self.turns.next).contains(id)
    }

    /// The person answered the card of `id`: whatever waits or comes next delivers it.
    pub(super) fn told(&self, id: &str) {
        lock(&self.turns.told).insert(id.to_owned());
    }

    /// Takes the task for a delivery once the one at work is over. `false` when there is nothing left
    /// for it to do, or another one waits already: that one takes what is there then.
    pub(super) async fn in_turn(&self, task: &Task, repo: &str) -> Result<bool, CaptainError> {
        let (id, repo) = (&task.id, Path::new(repo));
        let take = || lock(&self.in_flight).insert(id.clone());
        let mut waited = false;
        if !take() {
            if !lock(&self.turns.next).insert(id.clone()) {
                return Ok(false);
            }
            while !take() {
                if self.rt.shutdown.is_cancelled() {
                    return Ok(false);
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
            lock(&self.turns.next).remove(id);
            waited = true;
        }
        let told = lock(&self.turns.told).remove(id);
        if waited {
            let left = self.left_to_send(id, repo, told).await;
            if !matches!(left, Ok(true)) {
                if !self.waits.is_waiting(id) {
                    self.saved.forget(id);
                }
                lock(&self.in_flight).remove(id);
                return left;
            }
        }
        let tip = self.tip_of(id, repo).await;
        lock(&self.turns.from).insert(id.clone(), tip);
        Ok(true)
    }

    async fn tip_of(&self, id: &str, repo: &Path) -> String {
        let full = format!("refs/heads/{}", self.worktrees.branch_of(id));
        let args = ["rev-parse", "--verify", "--quiet", &full];
        let out = Box::pin(git(repo, &args, &self.worktrees.git_options(repo))).await;
        out.stdout.trim().to_owned()
    }

    /// Whether the branch has something that the delivery just over did not have before it, or the
    /// person said to try once more.
    async fn left_to_send(&self, id: &str, repo: &Path, told: bool) -> Result<bool, CaptainError> {
        if self.finished_tree(id)?.is_none() {
            return Ok(false);
        }
        if told {
            return Ok(true);
        }
        let tip = self.tip_of(id, repo).await;
        if lock(&self.turns.from).get(id) == Some(&tip) {
            return Ok(false);
        }
        let branch = self.worktrees.branch_of(id);
        let there = self.worktrees.remote_ref(repo, &branch).await;
        let args = ["rev-parse", "--verify", "--quiet", &there];
        let there = Box::pin(git(repo, &args, &self.worktrees.git_options(repo))).await;
        if there.stdout.trim() == tip {
            return Ok(false);
        }
        let base = self.worktrees.default_branch(repo).await;
        self.has_commits(repo, &branch, &base).await
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use crate::domains::git::ship::landing::tests::Setup;
    use crate::testkit::{commit_file, sh_git};

    /// "Done" once more while a delivery is at work, that one held here.
    async fn done_again(more: bool, answered: bool) -> (Setup, String) {
        let s = Setup::new();
        let origin = s.home.join("origin.git");
        let url = origin.to_str().unwrap();
        sh_git(&s.ws, &["clone", "-q", "--bare", ".", url]);
        sh_git(&s.ws, &["remote", "add", "origin", url]);
        let t = s.work("a", "a.txt", "one\n").await;
        s.passed(&t);
        assert!(s.ship.in_turn(&t, s.ws.to_str().unwrap()).await.unwrap());
        s.ship.begun(&t.id);
        if more {
            let rec = s.st.query(|c| c.worktree_for_task(&t.id)).unwrap();
            commit_file(Path::new(&rec.unwrap().path), "b.txt", "two\n");
        }
        let second = tokio::spawn({
            let (ship, id) = (Arc::clone(&s.ship), t.id.clone());
            async move {
                if answered {
                    ship.retry(&id).await;
                } else {
                    ship.ship(&id).await.unwrap();
                }
            }
        });
        while !s.ship.has_next(&t.id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // A third has nothing to add to the one that waits.
        assert_eq!(s.ship.ship(&t.id).await.unwrap(), None);
        super::lock(&s.ship.in_flight).remove(&t.id);
        second.await.unwrap();
        assert!(s.asks().is_empty(), "{:?}", s.asks());
        assert!(!s.ship.has_next(&t.id));
        assert!(super::lock(&s.ship.in_flight).is_empty());
        assert!(s.ship.saved.load().is_empty());
        let files = sh_git(&origin, &["ls-tree", "--name-only", "main"]);
        (s, files)
    }

    #[tokio::test]
    async fn what_is_done_while_the_last_delivery_runs_goes_out_after_it() {
        let (_s, files) = done_again(true, false).await;
        assert!(files.contains("b.txt"), "{files}");
    }

    #[tokio::test]
    async fn nothing_new_is_not_delivered_a_second_time() {
        let (_s, files) = done_again(false, false).await;
        assert!(!files.contains("a.txt"), "{files}");
    }

    /// "Try again", pressed the moment the card was there: the card closed, and nothing went out.
    #[tokio::test]
    async fn an_answer_while_the_last_delivery_ends_is_carried_out() {
        let (_s, files) = done_again(false, true).await;
        assert!(files.contains("a.txt"), "{files}");
    }
}
