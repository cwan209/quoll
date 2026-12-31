//! The agent of a task with subtasks works in its worktree too since 12/31: it commits there, looks
//! at other branches and leaves files half changed. Subtasks were merged into whatever was checked out:
//! with `main` there, into the person's own `main`, and the whole was done with nothing delivered
//! (exploratory round 284).

use std::path::Path;

use captain_core::{RunRole, RunState};
use captain_protocol::CaptainError;

use super::merge::Conflict;
use super::stray::OnBranch;
use super::{Worktrees, internal};
use crate::domains::git::checkout_state::{AWAY, CHANGING, half_way};

/// Git's words for a merge that changed files are in the way of.
const IN_THE_WAY: &str = "would be overwritten by merge";

impl Worktrees {
    /// `merge_child` where an agent of the task above may be at work.
    pub(super) async fn merge_below(
        &self,
        task_id: &str,
        cwd: &Path,
        branch: &str,
    ) -> Result<Option<Conflict>, CaptainError> {
        let busy = self.agent_at_work(task_id)?;
        self.back_on_branch(task_id).await?;
        let failed = self.merge_child(task_id, cwd, branch).await?;
        let Some((_, why)) = &failed else {
            return Ok(None);
        };
        self.while_changing(task_id, cwd, why)?;
        // Its turn ended while git looked: what it staged was left alone, and nothing waits for it
        // any more (exploratory round 285, right after a restart).
        if busy && !self.agent_at_work(task_id)? && why.contains(IN_THE_WAY) {
            return self.merge_child(task_id, cwd, branch).await;
        }
        Ok(failed)
    }

    /// Before a subtask is merged into `task_id`'s worktree: its own branch is checked out there.
    /// While its agent is in a turn nothing is touched: the merge waits for the end of that turn.
    pub(super) async fn back_on_branch(&self, task_id: &str) -> Result<(), CaptainError> {
        let Some(rec) = self.live_record(task_id).await? else {
            return Ok(());
        };
        let dir = Path::new(&rec.path);
        let at = self.raw(dir, &["symbolic-ref", "--quiet", "HEAD"]).await;
        if at.stdout.trim() == format!("refs/heads/{}", rec.branch) {
            return Ok(());
        }
        if self.agent_at_work(task_id)? {
            return Err(internal(format!(
                "{} is not on {},{AWAY}",
                rec.path, rec.branch
            )));
        }
        let why = match self.settle_record(&rec).await? {
            OnBranch::Yes | OnBranch::Moved(_) => return Ok(()),
            OnBranch::Stray(why) => why,
            // Only looked at, with nothing of its own there.
            OnBranch::Elsewhere(why) => {
                let clean = self.dirty_files(dir).await?.is_empty()
                    && half_way(dir, &self.git_options(dir)).await.is_none();
                let back = ["switch", "--quiet", "--no-guess", &rec.branch];
                if clean && self.raw(dir, &back).await.code == 0 {
                    let text = format!("{why}. {} is checked out again.", rec.branch);
                    return self.log_note(task_id, text);
                }
                why
            }
        };
        Err(internal(format!("{why},{AWAY}")))
    }

    /// Git refused a merge into `cwd` for files changed there: whether they are what its agent is
    /// at. That was told as a conflict, seconds before the agent committed them.
    fn while_changing(&self, task_id: &str, cwd: &Path, why: &str) -> Result<(), CaptainError> {
        if why.contains(IN_THE_WAY) && self.agent_at_work(task_id)? {
            return Err(internal(format!("{}{CHANGING}{why}", cwd.display())));
        }
        Ok(())
    }

    /// Whether the branch `now` is `own` renamed: git writes that in the branch's own reflog.
    pub(super) async fn was_renamed(&self, repo: &Path, own: &str, now: &str) -> bool {
        let log = ["reflog", "show", "--format=%gs", now, "--"];
        let from = format!("renamed {own} to {now}");
        let log = self.raw(repo, &log).await.stdout;
        log.lines().any(|l| l.ends_with(&from))
    }

    /// Git merges nothing while anything is staged, whatever the file. One that an agent staged
    /// and left kept every subtask out; unstaged it stays as it is and is in nobody's way.
    pub(super) async fn unstage(&self, task_id: &str, cwd: &Path) -> Result<(), CaptainError> {
        let staged = ["diff", "--cached", "--quiet"];
        if self.raw(cwd, &staged).await.code == 1 && !self.agent_at_work(task_id)? {
            self.g(cwd, &["reset", "--quiet"]).await?;
        }
        Ok(())
    }

    /// Whether an agent of the task itself is in a turn there.
    fn agent_at_work(&self, task_id: &str) -> Result<bool, CaptainError> {
        let runs = self.store().query(captain_core::Core::runs_active)?;
        Ok(runs.iter().any(|r| {
            r.run.task_id.as_deref() == Some(task_id)
                && matches!(r.run.role, RunRole::Worker | RunRole::Leader)
                && matches!(
                    r.run.state,
                    RunState::Starting | RunState::Working | RunState::WaitingPermission
                )
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use captain_core::domains::runs::TransitionParams;
    use captain_core::{Confidence, RunRole, RunState};
    use serde_json::json;

    use super::super::tests::fx;
    use crate::domains::git::checkout_state::is_half_way;
    use crate::testkit::{commit_file, create, live_run, sh_git};

    /// The leader did `does` in the worktree of a task that already has one subtask's work, then
    /// the next one is finished. Whether that went in, or what was said.
    async fn next_one(does: &[&[&str]], state: Option<RunState>) -> Result<bool, String> {
        let f = fx();
        let up = create(&f.store, json!({"title": "up"})).id;
        let dir = f.wt.ensure(&up).await.unwrap();
        let at = Path::new(&dir.path);
        let mut kids = Vec::new();
        for name in ["one", "two"] {
            let kid = create(&f.store, json!({"title": name, "parentId": up})).id;
            let kid = f.wt.ensure(&kid).await.unwrap();
            commit_file(Path::new(&kid.path), name, name);
            kids.push(kid.branch);
        }
        let merged = f.wt.merge_child(&up, at, &kids[0]).await.unwrap();
        assert!(merged.is_none(), "{merged:?}");
        for args in does {
            sh_git(at, args);
        }
        if let Some(to) = state {
            let run = live_run(&f.store, Some(&up), RunRole::Leader);
            // It starts at work.
            if to != RunState::Working {
                let p = TransitionParams {
                    id: run.id.clone(),
                    to,
                    confidence: Confidence::Certain,
                    signal: None,
                    exit_code: None,
                };
                f.store
                    .command_as("system", |c, ctx| c.run_transition(ctx, &p))
                    .unwrap();
            }
        }
        if let Err(e) = f.wt.back_on_branch(&up).await {
            return Err(e.body.message.clone());
        }
        let merged = f.wt.merge_child(&up, at, &kids[1]).await.unwrap();
        let tree = ["ls-tree", "--name-only", &dir.branch];
        let has = sh_git(at, &tree).lines().any(|l| l == "two");
        assert_eq!(merged.is_none(), has, "{merged:?}");
        Ok(has)
    }

    #[tokio::test]
    async fn a_subtask_goes_into_the_tasks_own_branch_whatever_is_checked_out() {
        let main: &[&str] = &["checkout", "-q", "--ignore-other-worktrees", "main"];
        for does in [
            &[main][..],
            &[&["branch", "-m", "feature/mine"]],
            &[&["checkout", "-q", "--detach"]],
        ] {
            assert_eq!(next_one(does, None).await, Ok(true), "{does:?}");
        }
    }

    #[tokio::test]
    async fn it_waits_while_the_agent_there_is_in_a_turn() {
        let does: &[&[&str]] = &[&["switch", "-q", "-c", "look", "main"]];
        let said = next_one(does, Some(RunState::Working)).await.unwrap_err();
        assert!(is_half_way(&said), "{said}");
        assert_eq!(next_one(does, Some(RunState::Idle)).await, Ok(true));
    }
}
