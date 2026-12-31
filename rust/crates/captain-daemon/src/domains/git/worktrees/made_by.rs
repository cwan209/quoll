//! Which task made a branch that is not its own. A step split its work into two branches and opened a
//! PR for one; the person pushed the other and opened that PR themselves, so nothing said which step
//! it came out of (Luke, 12/31). git keeps when a branch was made, and Quoll who was at work then.

use std::collections::BTreeMap;
use std::path::Path;

use captain_core::{RunListParams, RunRole};
use captain_protocol::CaptainError;

use super::Worktrees;
use crate::clock::ms_from_iso;

/// How far apart git's two notes of one `git switch -c` can be, in seconds.
const TOGETHER_S: i64 = 2;

/// The moment in `<what>@{<unix time>}` at the start of a line, and what follows it.
fn stamped(line: &str) -> Option<(i64, &str)> {
    let (_, rest) = line.split_once("@{")?;
    let (at, why) = rest.split_once('}')?;
    Some((at.parse().ok()?, why.trim()))
}

/// Whether the person made `branch` at `made`: their own checkout went to it then.
fn is_theirs(head_log: &str, branch: &str, made: i64) -> bool {
    head_log.lines().filter_map(stamped).any(|(at, why)| {
        (at - made).abs() <= TOGETHER_S
            && why.starts_with("checkout: ")
            && why.rsplit_once(" to ").is_some_and(|(_, to)| to == branch)
    })
}

impl Worktrees {
    /// The task whose worker was the only one at work in the repository when `branch`, which has or
    /// had the commit `sha`, was made there. `None`: the person made it, or it is not clear.
    pub async fn maker_of_branch(
        &self,
        branch: &str,
        sha: &str,
    ) -> Result<Option<String>, CaptainError> {
        let mut by_repo: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for r in self.store().query(captain_core::Core::worktrees_all)? {
            by_repo.entry(r.repo).or_default().push(r.task_id);
        }
        for (repo, tasks) in by_repo {
            let dir = Path::new(&repo);
            if !dir.is_dir() || self.raw(dir, &["cat-file", "-e", sha]).await.code != 0 {
                continue;
            }
            let refname = format!("refs/heads/{branch}");
            let log = ["log", "-g", "--date=unix", "--format=%gd %gs"];
            let of = |what: &'static str| [&log[..], &[what, "--"]].concat();
            let made = self.raw(dir, &[&log[..], &[&refname, "--"]].concat()).await;
            let Some((made, _)) = made.stdout.lines().last().and_then(stamped) else {
                continue;
            };
            if is_theirs(&self.raw(dir, &of("HEAD")).await.stdout, branch, made) {
                return Ok(None);
            }
            let mut at_work = Vec::new();
            for id in tasks {
                if self.worked_at(&id, made)? {
                    at_work.push(id);
                }
            }
            return Ok(match &at_work[..] {
                [one] => Some(one.clone()),
                _ => None,
            });
        }
        Ok(None)
    }

    /// Whether a worker of the task was there at `at`, in seconds.
    fn worked_at(&self, task_id: &str, at: i64) -> Result<bool, CaptainError> {
        let p = RunListParams {
            task_id: Some(task_id.to_owned()),
            limit: Some(200),
            ..RunListParams::default()
        };
        let runs = self.store().query(|c| c.run_list(&p))?.items;
        // git has whole seconds.
        let secs = |t: &str| ms_from_iso(t).map(|ms| ms.div_euclid(1000));
        Ok(runs.iter().any(|r| {
            r.role == RunRole::Worker
                && secs(&r.created_at).is_some_and(|t| t <= at)
                && r.ended_at.as_deref().and_then(secs).is_none_or(|t| at <= t)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_the_person_went_to_as_it_was_made_is_theirs() {
        let log = "\
HEAD@{1798700100} commit: more
HEAD@{1798700001} checkout: moving from main to store-base
HEAD@{1798600000} checkout: moving from main to other";
        assert!(is_theirs(log, "store-base", 1_798_700_000));
        assert!(!is_theirs(log, "store", 1_798_700_000));
        // Looked at later: an agent had made it.
        assert!(!is_theirs(log, "store-base", 1_798_690_000));
        assert!(!is_theirs(log, "other", 1_798_700_000));
        assert_eq!(stamped("x"), None);
    }
}
