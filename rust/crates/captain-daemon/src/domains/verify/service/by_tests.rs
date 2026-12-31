//! A subtask that nobody marked for a check of its own is finished by its tests, without a verifier
//! (Luke 12/25: only what matters gets one, and the whole once at the end). A worker's word is not
//! enough: the daemon saw them pass on these very files, or runs them itself. Whatever the tests do
//! not show, or where there are none, a verifier looks at as before.

use std::path::Path;
use std::sync::Arc;

use captain_adapters::no_tests::{ran_no_tests, runs_tests};
use captain_core::domains::verdicts::RecordVerdictParams;
use captain_core::{Task, TaskIntent, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::super::shell::OUTPUT_TAIL;
use super::super::uncommitted::of_the_worker;
use super::proven::Again;
use super::{Flight, TaskPlace, Verify, VerifyOut, proven};
use crate::domains::git::ship::recheck::LOOK_AFTER;
use crate::domains::git::worktrees::OwnWork;

/// What was handed over, with the person's own checks that passed on it.
pub(super) struct Work<'a> {
    pub task: &'a Task,
    pub place: &'a TaskPlace,
    pub own: Option<&'a OwnWork>,
    pub commands: &'a [String],
    pub since: i64,
}

/// What stands for a verifier's word.
enum Proof {
    /// Its subtasks each had their check, and the whole gets one.
    Subtasks,
    /// The person's own checks, whose verdict is recorded already.
    OwnCommands,
    Tests(String),
    /// The check the whole passed before, and its tests now (`held.rs`).
    Before(Option<String>),
}

impl Verify {
    /// Finishes the task on its tests. `None`: a verifier has to check it.
    pub(super) async fn passed_by_tests(
        self: &Arc<Self>,
        work: &Work<'_>,
    ) -> Result<Option<VerifyOut>, CaptainError> {
        let (task, since) = (work.task, work.since);
        let held = self.held(work).await?;
        if !held && (self.needs_verifier(task)? || !self.small_enough(work).await?) {
            return Ok(None);
        }
        let worded = self.log_head();
        let before = self.worktrees.state_of(work.place).await?;
        let proof = self.proof(work, held).await?;
        // The task moved on while its tests ran.
        self.drop_withdrawn(&task.id)?;
        if !self.in_commands(&task.id, since) {
            return Ok(Some(VerifyOut::none()));
        }
        let Some(proof) = proof else {
            return Ok(None);
        };
        // Tests that write into the worktree leave something to look at.
        if self.worktrees.state_of(work.place).await? != before {
            return Ok(None);
        }
        let _acting = self.acting.read().await;
        let verdict = match &proof {
            Proof::Tests(line) | Proof::Before(Some(line)) => {
                Some(self.record(&RecordVerdictParams {
                    task_id: task.id.clone(),
                    run_id: self.worker_of(&task.id)?.map(|w| w.id),
                    verifier_run_id: None,
                    stage: VerdictStage::Commands,
                    result: VerdictResult::Pass,
                    passed: None,
                    total: None,
                    summary: format!("tests passed: `{line}`"),
                })?)
            }
            Proof::Subtasks | Proof::OwnCommands | Proof::Before(None) => None,
        };
        self.worktrees.pin_judged(&task.id, &before).await;
        // Its status is about to change by this check, which must not drop itself for it.
        self.lock().in_flight.remove(&task.id);
        if !self.pass(&task.id, since, worded)? {
            // The criteria changed meanwhile: a verifier reads the new ones.
            let mut st = self.lock();
            st.in_flight
                .entry(task.id.clone())
                .or_insert(Flight::Commands(since));
            return Ok(None);
        }
        self.saved.done(&task.id, 0);
        self.note(
            &task.id,
            &match proof {
                Proof::Before(_) => {
                    "Not checked as a whole again: it passed before, since then only what was merged came in, each conflict was checked in its own subtask, and the tests pass on all of it.".into()
                }
                _ if task.parent_id.is_none() => format!(
                    "Finished on its tests: a small task that brought its own. {LOOK_AFTER}"
                ),
                Proof::Subtasks => {
                    "Finished without a verifier: its subtasks are done, and the main task is checked as a whole at the end.".into()
                }
                Proof::OwnCommands | Proof::Tests(_) => {
                    "Finished on its tests, without a verifier: the plan does not ask for one here, and the main task is checked as a whole at the end.".into()
                }
            },
        )?;
        Ok(Some(VerifyOut {
            verdict,
            ..VerifyOut::none()
        }))
    }

    /// One that a verifier sent back is for a verifier to look at again, and so is a main task that is
    /// done: this is the check that comes after (`git/ship/recheck.rs`).
    fn needs_verifier(&self, task: &Task) -> Result<bool, CaptainError> {
        if task.parent_id.is_none() && task.intent == TaskIntent::Done {
            return Ok(true);
        }
        self.store.query(|c| {
            let last = c.verdict_list(&task.id)?;
            let last = last.iter().find(|v| v.stage == VerdictStage::Verifier);
            Ok(last.is_some_and(|v| v.result != VerdictResult::Pass)
                || c.has_own_check(task, false)?)
        })
    }

    async fn proof(&self, work: &Work<'_>, held: bool) -> Result<Option<Proof>, CaptainError> {
        let (task, dir) = (work.task, Path::new(work.place.path()));
        let split = self.is_split(&task.id)?;
        let Some(own) = work.own else {
            return Ok(split.then_some(Proof::Subtasks));
        };
        // Only commits reach the result.
        let left = of_the_worker(&self.worktrees, &task.id, work.place.path(), &own.base).await;
        if !left.is_empty() {
            return Ok(None);
        }
        if held {
            if work.commands.iter().any(|c| runs_tests(c)) {
                return Ok(Some(Proof::Before(None)));
            }
            let tests = self.tests_of_whole(work, dir).await?;
            return Ok(tests.map(|t| Proof::Before(Some(t))));
        }
        if split {
            return Ok(Some(Proof::Subtasks));
        }
        if self.worktrees.same_as(dir, &own.base).await {
            return Ok(None);
        }
        // Nobody looks at a main task again: a linter that passed is no test of it (exploratory
        // TQ152, 12/28).
        let tested = task.parent_id.is_some() || work.commands.iter().any(|c| runs_tests(c));
        if !work.commands.is_empty() && tested {
            return Ok(Some(Proof::OwnCommands));
        }
        let seen = self.proven.on(dir).await;
        // Running a narrower one again would show nothing about the one that failed.
        if proven::tests_failed(&seen) {
            return Ok(None);
        }
        if let Some(line) = proven::tests_passed(&seen) {
            return Ok(Some(Proof::Tests(line)));
        }
        self.run_again(work, dir).await
    }

    /// Whether subtasks do the work of `id`. With all of them cancelled it did the work itself.
    pub(super) fn is_split(&self, id: &str) -> Result<bool, CaptainError> {
        self.store.query(|c| {
            let nodes = c.task_nodes_around(&[id])?;
            Ok(nodes.values().any(|n| {
                let t = &n.task;
                t.parent_id.as_deref() == Some(id)
                    && t.archived_at.is_none()
                    && t.intent != TaskIntent::Cancelled
            }))
        })
    }

    /// Runs the tests its worker ran, where a pipe hid how they ended or a file changed since. If
    /// they fail, a verifier finds out why: it may be this run's surroundings.
    async fn run_again(&self, work: &Work<'_>, dir: &Path) -> Result<Option<Proof>, CaptainError> {
        let id = &work.task.id;
        let Some(again) = self
            .proven
            .tests_of(id)
            .filter(|a| proven::belongs(&a.dir, dir))
        else {
            return Ok(None);
        };
        Ok(self.run_tests(work, dir, again).await?.map(Proof::Tests))
    }

    /// Runs `again` on the files in `dir`. `None`: it failed, or no test ran.
    pub(super) async fn run_tests(
        &self,
        work: &Work<'_>,
        dir: &Path,
        again: Again,
    ) -> Result<Option<String>, CaptainError> {
        let id = &work.task.id;
        let tests = again.line.clone();
        let began = self.rt.clock.now_ms();
        let live = self
            .checks
            .begin(id, std::slice::from_ref(&tests), &self.rt.clock);
        let ran = self.run_commands(id, &again.dir, &live, work.since).await?;
        let Some(result) = ran.and_then(|r| r.into_iter().next()) else {
            return Ok(None);
        };
        // Of a long output only the end is here, which may be another runner's.
        let whole = result.output.len() < OUTPUT_TAIL;
        if result.ok && whole && ran_no_tests(&tests, &result.output) {
            return Ok(None);
        }
        self.proven.ran(id, dir, again, &result, began).await;
        Ok(result.ok.then_some(tests))
    }
}

#[cfg(test)]
#[path = "by_tests_tests.rs"]
mod tests;
