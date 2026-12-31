//! The commit a task's work stood at when it was last looked at: by the check that passed it, or by
//! the card that asked the person to deliver it. The branch may go on after that (a process its
//! agent left behind, a person in its terminal), and the new commits landed on the default branch
//! with the word "passed" on them (exploratory test, 12/23). Kept as `refs/captain/checked/<task>`:
//! no branch, so it is never pushed or merged.

use std::path::Path;

use captain_protocol::{CaptainError, ErrorCode};

use super::Worktrees;
use super::naming::may_be_of;

const CHECKED: &str = "refs/captain/checked/";

fn checked_ref(task_id: &str) -> String {
    format!("{CHECKED}{task_id}")
}

/// The commit of the last check that finished the task. A later check that was dropped or ended
/// without a verdict leaves it alone.
fn passed_ref(task_id: &str) -> String {
    format!("refs/captain/passed/{task_id}")
}

/// More commits of its own than this are new work, not the mending of a merge.
const FEW: usize = 3;

/// What a branch got since its work was looked at.
#[derive(Debug, PartialEq, Eq)]
pub struct Since {
    /// The commit that was looked at.
    pub checked: String,
    /// Merges, with the files that somebody changed by hand in them. None: git made it alone.
    pub merges: Vec<(String, Vec<String>)>,
    /// Commits of the task's own, each as `` `sha` "subject" ``.
    pub own: Vec<String>,
}

impl Worktrees {
    /// None unless the branch of `task_id` took in other work since it was looked at, and hardly
    /// more than that. `base`: where its own commits start now (`own_base`).
    pub async fn since_checked(&self, repo: &Path, task_id: &str, base: &str) -> Option<Since> {
        let checked = self.checked_commit(repo, task_id).await?;
        let known = ["merge-base", "--is-ancestor", base, &checked];
        // 1 is "no"; anything else, git could not tell.
        if self.raw(repo, &known).await.code != 1 {
            return None;
        }
        let tip = format!("refs/heads/{}", self.branch_of(task_id));
        let not = [format!("^{checked}"), format!("^{base}")];
        let range = [not[0].as_str(), not[1].as_str(), tip.as_str()];
        let list = [&["rev-list", "--reverse", "--merges"][..], &range[..]].concat();
        let mut merges = Vec::new();
        for sha in self.g(repo, &list).await.ok()?.lines() {
            let by_hand = ["show", "--remerge-diff", "--name-only", "--format=", sha];
            // An older git does not know it.
            let files = self.g(repo, &by_hand).await.ok()?;
            let files = files.lines().filter(|l| !l.is_empty());
            merges.push((sha.to_owned(), files.map(str::to_owned).collect()));
        }
        let log = ["log", "--reverse", "--no-merges", "--format=`%h` \"%s\""];
        let own = self.g(repo, &[&log[..], &range[..]].concat()).await.ok()?;
        let own: Vec<String> = own.lines().map(str::to_owned).collect();
        (!merges.is_empty() && own.len() <= FEW).then_some(Since {
            checked,
            merges,
            own,
        })
    }

    /// The commit that was looked at, when only the task's own work came after it: no other work was
    /// taken in from the branch it starts at (`base`, see `since_checked`). And whether any came.
    pub async fn went_on_from(
        &self,
        repo: &Path,
        task_id: &str,
        base: &str,
    ) -> Option<(String, bool)> {
        let checked = self.checked_commit(repo, task_id).await?;
        self.went_on(repo, task_id, base, checked).await
    }

    /// The same from the commit that passed.
    pub async fn went_on_from_pass(
        &self,
        repo: &Path,
        task_id: &str,
        base: &str,
    ) -> Option<(String, bool)> {
        let passed = self.still_in(repo, task_id, &passed_ref(task_id)).await?;
        self.went_on(repo, task_id, base, passed).await
    }

    async fn went_on(
        &self,
        repo: &Path,
        task_id: &str,
        base: &str,
        checked: String,
    ) -> Option<(String, bool)> {
        let known = ["merge-base", "--is-ancestor", base, &checked];
        if self.raw(repo, &known).await.code != 0 {
            return None;
        }
        let tip = format!("refs/heads/{}", self.branch_of(task_id));
        let tip = self.g(repo, &["rev-parse", &tip]).await.ok()?;
        let went_on = tip.trim() != checked;
        Some((checked, went_on))
    }

    /// The work of `task_id` was looked at as its branch stands now.
    pub async fn pin_checked(&self, repo: &Path, task_id: &str) -> Result<(), CaptainError> {
        let tip = format!("refs/heads/{}", self.branch_of(task_id));
        self.g(repo, &["update-ref", &checked_ref(task_id), &tip])
            .await?;
        Ok(())
    }

    /// The same for a verdict about `state` (see `state`, whose first line is HEAD): a commit that
    /// comes while the verdict is acted on is not in it. Without a branch of its own nothing of the
    /// task lands.
    pub async fn pin_judged(&self, task_id: &str, state: &str) {
        self.pin(task_id, &checked_ref(task_id), state).await;
    }

    /// The same for a verdict that finished the task.
    pub async fn pin_passed(&self, task_id: &str, state: &str) {
        self.pin(task_id, &passed_ref(task_id), state).await;
    }

    async fn pin(&self, task_id: &str, name: &str, state: &str) {
        let Ok(Some(w)) = self.store().query(|c| c.worktree_for_task(task_id)) else {
            return;
        };
        let Some(head) = state
            .lines()
            .next()
            .map(str::trim)
            .filter(|h| !h.is_empty())
        else {
            return;
        };
        let pin = ["update-ref", name, head];
        if let Err(err) = self.g(Path::new(&w.repo), &pin).await {
            tracing::warn!(task = task_id, error = %err, "could not note which commit was checked");
        }
    }

    /// The commit that was looked at, if the task's branch still has it.
    pub async fn checked_commit(&self, repo: &Path, task_id: &str) -> Option<String> {
        self.still_in(repo, task_id, &checked_ref(task_id)).await
    }

    async fn still_in(&self, repo: &Path, task_id: &str, name: &str) -> Option<String> {
        let tip = format!("refs/heads/{}", self.branch_of(task_id));
        let inside = ["merge-base", "--is-ancestor", name, &tip];
        if self.raw(repo, &inside).await.code != 0 {
            return None;
        }
        let sha = self.g(repo, &["rev-parse", name]).await.ok()?;
        Some(sha.trim().to_owned())
    }

    async fn there(&self, repo: &Path, name: &str) -> bool {
        let known = ["rev-parse", "--verify", "--quiet", name];
        self.raw(repo, &known).await.code == 0
    }

    pub async fn drop_checked(&self, repo: &Path, task_id: &str) {
        for name in [checked_ref(task_id), passed_ref(task_id)] {
            let _ = self.raw(repo, &["update-ref", "-d", &name]).await;
        }
    }

    /// The same once `branch` is deleted. Its task is deleted before it, and its record with that.
    pub(super) async fn drop_checked_of_gone(&self, repo: &Path, branch: &str) {
        let all = ["for-each-ref", "--format=%(refname)", CHECKED];
        for full in self.raw(repo, &all).await.stdout.lines() {
            if let Some(id) = full.strip_prefix(CHECKED)
                && may_be_of(branch, id)
                && self
                    .task(id)
                    .is_err_and(|e| e.body.code == ErrorCode::NotFound)
            {
                self.drop_checked(repo, id).await;
            }
        }
    }

    /// Commits of `tip` that came after that, oldest first, each as `` `sha` "subject" ``. Not
    /// those of `base`, nor merges, nor the looked-at ones rebased. Empty where nothing was kept.
    pub async fn came_after(
        &self,
        repo: &Path,
        task_id: &str,
        tip: &str,
        base: &str,
    ) -> Result<Vec<String>, CaptainError> {
        let checked = checked_ref(task_id);
        if !self.there(repo, &checked).await {
            return Ok(Vec::new());
        }
        let range = format!("{checked}...{tip}");
        let mut log = vec![
            "log",
            "--reverse",
            "--no-merges",
            "--cherry-pick",
            "--right-only",
            "--format=`%h` \"%s\"",
            &range,
            "--not",
        ];
        // The default branch may be known only here, or only as fetched.
        let bases = [
            format!("refs/heads/{base}"),
            self.remote_ref(repo, base).await,
        ];
        for b in &bases {
            if self.there(repo, b).await {
                log.push(b);
            }
        }
        let out = self.g(repo, &log).await?;
        Ok(out.lines().map(ToOwned::to_owned).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::super::tests::fx;
    use crate::testkit::{commit_file, create, sh_git};

    /// The local default branch is behind, and the remote has another name than origin.
    #[tokio::test]
    async fn work_of_others_taken_in_from_a_remote_is_not_the_tasks() {
        let f = fx();
        let repo = f.tmp.path().join("ws");
        let hub = f.tmp.path().join("hub.git");
        let hub = hub.to_str().unwrap();
        sh_git(&repo, &["init", "-q", "--bare", "-b", "main", hub]);
        sh_git(&repo, &["remote", "add", "company", hub]);
        sh_git(&repo, &["push", "-q", "company", "HEAD:main"]);
        let task = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&task.id).await.unwrap();
        let at = Path::new(&w.path);
        commit_file(at, "own.txt", "own\n");
        f.wt.pin_checked(&repo, &task.id).await.unwrap();

        let other = f.tmp.path().join("other");
        sh_git(&repo, &["clone", "-q", hub, other.to_str().unwrap()]);
        commit_file(&other, "theirs.txt", "theirs\n");
        sh_git(&other, &["push", "-q", "origin", "main"]);
        sh_git(&repo, &["fetch", "-q", "company"]);
        let merge = ["merge", "-q", "--no-edit", "refs/remotes/company/main"];
        sh_git(at, &merge);

        let came = || f.wt.came_after(&repo, &task.id, &w.branch, "main");
        assert_eq!(came().await.unwrap(), Vec::<String>::new());
        commit_file(at, "late.txt", "late\n");
        assert_eq!(came().await.unwrap().len(), 1);
    }
}
