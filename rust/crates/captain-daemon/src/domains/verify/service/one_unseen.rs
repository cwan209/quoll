//! One criterion that could not be checked, on a task whose tests passed. It became a card with
//! "Accept as is" as its only answer, about a page the verifier's browser would not type into (real
//! Claude, 12/28): nothing for the person to decide. Such a task is done, and the news of it names
//! the point.

use std::path::Path;
use std::sync::Arc;

use captain_core::domains::verdicts::RecordVerdictParams;
use captain_core::{Core, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::findings::nothing_failed;
use super::{Panel, Verify, proven};

/// How the summary of such a pass starts.
const LEAD: &str = "One point could not be checked, all others hold and the tests passed.";
const MARK: &str = "- [unchecked]";

/// Whether only a single one of several criteria is open.
fn only_one(v: &Verdict) -> bool {
    nothing_failed(v)
        && v.passed
            .zip(v.total)
            .is_some_and(|(p, t)| p > 1 && p + 1 == t)
}

/// For the news that the task is done; empty for any other.
pub(crate) fn told(c: &Core, task_id: &str) -> Result<String, CaptainError> {
    let all = c.verdict_list(task_id)?;
    let point = all
        .first()
        .and_then(|v| v.summary.strip_prefix(LEAD))
        .and_then(|s| s.lines().find_map(|l| l.trim_start().strip_prefix(MARK)));
    Ok(point.map_or_else(String::new, |p| {
        format!("\nOne point could not be checked: \"{}\". Say so in the same message, in one short line and without a card.", p.trim())
    }))
}

impl Verify {
    /// Finishes the task; false when somebody has to decide. Where a mistake costs a lot, or subtasks
    /// were put together, a point nobody saw stays the person's.
    pub(super) async fn passed_but_one(
        self: &Arc<Self>,
        task: &Task,
        flight: &Panel,
        v: &Verdict,
    ) -> Result<bool, CaptainError> {
        if !only_one(v)
            || task.parent_id.is_some()
            || self.is_split(&task.id)?
            || self.is_careful(task)?
        {
            return Ok(false);
        }
        let place = self.worktrees.place(&task.id).await?;
        let seen = self.proven.on(Path::new(place.path())).await;
        if proven::tests_failed(&seen) || proven::tests_passed(&seen).is_none() {
            return Ok(false);
        }
        self.record(&RecordVerdictParams {
            task_id: task.id.clone(),
            run_id: self.worker_of(&task.id)?.map(|w| w.id),
            verifier_run_id: None,
            stage: VerdictStage::Verifier,
            result: VerdictResult::Pass,
            passed: v.passed,
            total: v.total,
            summary: format!("{LEAD}\n{}", v.summary),
        })?;
        if !self.pass(&task.id, flight.since, flight.worded)? {
            self.check_reworded(&task.id, &flight.models, flight.since)
                .await?;
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "one_unseen_tests.rs"]
mod tests;
