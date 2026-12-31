//! Commits for the PR of another task. A subtask had solved the conflicts of a PR that goes out from a
//! sibling's branch, and of the one stacked on it. It could push to neither, so the person got two `git push`
//! commands to run (Luke, 12/31). Never forced, and only what belongs to that PR goes.

use std::collections::BTreeSet;
use std::path::Path;

use captain_core::Task;
use captain_protocol::{CaptainError, ErrorCode};

use super::named::is_named;
use super::{Outcome, pushed, refuse};
use crate::domains::captain::pr_words::{forbids_push, is_about, keeps_in};
use crate::domains::captain::service::lately::written_lately;
use crate::domains::git::cmd::git;
use crate::domains::git::ship::ShipTrees;
use crate::domains::git::worktrees::Theirs;
use crate::domains::sources::pace::PrMoved;
use crate::run_control::short_id;

/// Of a task's own commits, how many are looked at for the one that goes to the PR.
const LOOKED_AT: usize = 200;

/// What of a task's branch can go to the PR.
#[derive(Debug, PartialEq, Eq)]
enum Fit {
    Commit(String),
    /// The PR has it already.
    There,
    /// Every commit that has the PR's own also has work of the tree that is not in the PR.
    Mixed,
    /// Every such commit also has what somebody took out of the PR since.
    TakenOut,
    /// The PR's own commits were never taken in.
    Apart,
}

impl ShipTrees {
    /// Puts `task`'s commits on the open PR at `url` when that goes out from the branch of another task.
    /// `None`: it does not.
    pub(super) async fn to_anothers(
        &self,
        task: &Task,
        url: &str,
    ) -> Result<Option<Outcome>, CaptainError> {
        let Some(rec) = self.store.query(|c| c.worktree_for_task(&task.id))? else {
            return Ok(None);
        };
        let Ok(pr) = self.seen(Some(&task.id), url).await else {
            return Ok(None);
        };
        let Some(owner) = self.owner(&pr)?.filter(|o| o.id != task.id) else {
            return Ok(None);
        };
        if pr.state != "OPEN" {
            return Ok(None);
        }
        let repo = Path::new(&rec.repo);
        let number = url.rsplit('/').next().unwrap_or_default();
        let branch = pr.head_ref_name.as_str();
        let theirs = self.worktrees.fetch_branch(repo, branch).await?;
        let there = self.commit_at(repo, &theirs).await?;
        if there != pr.head_ref_oid {
            return Err(refuse(
                ErrorCode::Conflict,
                format!("#{number} is not where {branch} is on origin: nothing was pushed"),
                "somebody may be pushing right now: run it again in a minute",
            ));
        }
        let default = self.worktrees.default_branch(repo).await;
        let main = self.worktrees.fetch_branch(repo, &default).await?;
        let mine = format!("refs/heads/{}", self.worktrees.branch_of(&task.id));
        let fit = (self.fit(repo, &mine, &rec.base_sha, (&theirs, &there, &main))).await?;
        let out = |sha: String, pushed| Outcome {
            url: url.to_owned(),
            branch: branch.to_owned(),
            head_sha: sha,
            pushed,
        };
        let sha = match fit {
            Fit::There => return Ok(Some(out(there, false))),
            Fit::Commit(sha) => sha,
            _ => return Err(unfit(number, &there, &main, &fit)),
        };
        (self.upload_lfs(repo, &self.worktrees.branch_of(&task.id)))
            .await
            .map_err(|why| CaptainError::new(ErrorCode::Conflict, why))?;
        let own = self.worktrees.branch_of(&task.id);
        let sent = self.worktrees.push_commit(repo, &own, &sha, branch).await;
        if sent.code != 0 {
            let why = sent.stderr.trim();
            return Err(refuse(
                ErrorCode::Conflict,
                format!("Could not push to {branch}: {why}"),
                crate::domains::git::ship::open_pr::push_hint(why),
            ));
        }
        pushed::record(&self.rt.config.home, &sha, self.rt.clock.now_ms());
        self.rt.bus.emit(&PrMoved);
        self.follow(&owner, repo, branch).await;
        let from = short_id(&task.id);
        self.note(
            &owner.id,
            format!("Commits of {from} went to its PR: {url}"),
        )?;
        self.note(
            &task.id,
            format!(
                "Its commits went to {url}, the PR of {}",
                short_id(&owner.id)
            ),
        )?;
        tracing::info!(
            task = task.id,
            owner = owner.id,
            url,
            "commits went to another task's PR"
        );
        Ok(Some(out(sha, true)))
    }

    /// Brings the owner's branch here up to its PR: the next look at that PR would find it behind, and wake the
    /// owner's agent for a conflict that is solved.
    async fn follow(&self, owner: &Task, repo: &Path, branch: &str) {
        if self.worktrees.branch_of(&owner.id) != branch {
            return;
        }
        // The commits are on the PR either way.
        match self.worktrees.take_from(repo, owner, branch).await {
            Ok(Theirs::Merged(_)) => {}
            Ok(other) => tracing::info!(owner = owner.id, ?other, "its branch stays behind its PR"),
            Err(e) => {
                tracing::warn!(owner = owner.id, "its branch stays behind its PR: {e}");
            }
        }
    }

    /// The newest commit of `mine` that has all of the PR (`theirs`, at `there`) and nothing the tree had made
    /// when the task began and the PR has not: that is for another PR. Nor what somebody took out of the PR:
    /// the push brought it back (exploratory test, 12/31).
    async fn fit(
        &self,
        repo: &Path,
        mine: &str,
        base: &str,
        (theirs, there, main): (&str, &str, &str),
    ) -> Result<Fit, CaptainError> {
        let beyond = async |tip: &str| self.listed(repo, &[tip, "--not", there, main]).await;
        let all = beyond(mine).await?;
        if all.is_empty() {
            return Ok(Fit::There);
        }
        let others: BTreeSet<String> = beyond(base).await?.into_iter().collect();
        let taken_out = async |tip: &str| {
            let old = self.worktrees.taken_out_there(repo, tip, theirs).await;
            matches!(old, Some(Some(_)))
        };
        let dropped = taken_out(mine).await;
        let (mut has_it, mut back) = (false, false);
        for sha in all.iter().take(LOOKED_AT) {
            if !self.worktrees.is_ancestor(repo, there, sha).await {
                continue;
            }
            has_it = true;
            if others.is_empty() || !beyond(sha).await?.iter().any(|c| others.contains(c)) {
                if dropped && taken_out(sha).await {
                    back = true;
                    continue;
                }
                return Ok(Fit::Commit(sha.clone()));
            }
        }
        // Run a second time: what is left is the merge into the task's own branch.
        if has_it && pushed::went_by_us(&self.rt.config.home, there) {
            return Ok(Fit::There);
        }
        Ok(match (has_it, back) {
            (_, true) => Fit::TakenOut,
            (true, _) => Fit::Mixed,
            _ => Fit::Apart,
        })
    }

    async fn listed(&self, repo: &Path, what: &[&str]) -> Result<Vec<String>, CaptainError> {
        let args = [&["rev-list", "--topo-order"], what].concat();
        let opts = self.worktrees.git_options(repo);
        let out = Box::pin(git(repo, &args, &opts)).await;
        if out.code != 0 {
            return Err(CaptainError::new(ErrorCode::Internal, out.stderr.trim()));
        }
        Ok(out.stdout.lines().map(str::to_owned).collect())
    }

    /// Whether they said, in the chat or for `task`, to keep commits off the PR at `url`.
    pub(super) fn is_left_alone(&self, task: &Task, url: &str) -> Result<bool, CaptainError> {
        let now = self.rt.clock.now_ms();
        let (chat, said) = (self.store)
            .query(|c| Ok((written_lately(c, url, now)?, c.persons_words(&task.id)?)))?;
        Ok(left_alone(&chat, url) || left_alone(&said, url))
    }
}

/// Whether they said to keep commits off the PR at `url`. That holds until they ask for them: a question about
/// the PR afterwards does not lift it.
fn left_alone(chat: &[String], url: &str) -> bool {
    if chat.last().is_some_and(|t| forbids_push(t)) {
        return true;
    }
    for said in chat.iter().rev().filter(|t| is_about(t, url)) {
        if keeps_in(said, url) || forbids_push(said) {
            return true;
        }
        if is_named(std::slice::from_ref(said), url) {
            return false;
        }
    }
    false
}

fn unfit(number: &str, there: &str, main: &str, fit: &Fit) -> CaptainError {
    let why = match fit {
        Fit::Mixed => {
            format!("this task's branch also has work of its tree that is not for #{number}")
        }
        Fit::TakenOut => {
            format!("somebody took commits out of #{number} that this task's branch still has")
        }
        _ => format!("this task's branch does not have the commits of #{number} yet"),
    };
    refuse(
        ErrorCode::Conflict,
        format!("{why}: nothing was pushed"),
        format!(
            "make a commit for #{number} alone: `git worktree add --detach \"$TMPDIR/pr-{number}\" {there}`, there `git merge {main}` or your change, commit and test it, then `git merge <that commit>` in the task's own worktree, remove the other one, and run this again: it finds the commit. No need to ask the person, and give them no `git push`"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/9811";

    #[test]
    fn a_question_does_not_lift_what_they_forbade() {
        let alone = |said: &[&str]| {
            let said: Vec<String> = said.iter().map(|s| (*s).to_owned()).collect();
            left_alone(&said, URL)
        };
        let no = "don't push anything to 9811 yet";
        let ask = "why is 9811 still in conflict?";
        assert!(!alone(&[]) && !alone(&[ask]));
        assert!(alone(&[no]) && alone(&[no, ask]) && alone(&[no, "ok", ask]));
        assert!(alone(&["先别推 9811", "9811 怎么还有冲突？"]));
        assert!(!alone(&[no, "push it to #9811 now"]));
        assert!(!alone(&[no, "把修好的推到 #9811"]));
    }
}
