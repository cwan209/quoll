//! Criteria that could not be checked, on work where nothing failed. Each became a card with "Accept as
//! is" as its only answer, about a page the verifier's browser would not type into (real Claude, 12/28):
//! nothing for the person to decide. Such a task is done, and the news of it names the points (Luke
//! 12/31: small ones make no card).

use std::path::Path;
use std::sync::Arc;

use captain_core::domains::verdicts::RecordVerdictParams;
use captain_core::{Core, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::findings::nothing_failed;
use super::{Panel, Verify, proven};

/// How the summary of such a pass starts.
const LEAD: &str = "Not every point could be checked. Nothing failed, and the others hold.";
const MARK: &str = "- [unchecked]";

/// Whether more of its criteria hold than are open. Of one with a single criterion nothing was seen.
fn most_hold(v: &Verdict) -> bool {
    let score = v.passed.zip(v.total);
    nothing_failed(v) && score.is_some_and(|(p, t)| p > t - p)
}

/// For the news that the task is done; empty for any other.
pub(crate) fn told(c: &Core, task_id: &str) -> Result<String, CaptainError> {
    let all = c.verdict_list(task_id)?;
    let Some(summary) = all.first().and_then(|v| v.summary.strip_prefix(LEAD)) else {
        return Ok(String::new());
    };
    let points = summary.lines().map(str::trim_start);
    let points = points.filter_map(|l| l.strip_prefix(MARK));
    let points: Vec<String> = points.map(|p| format!("\"{}\"", p.trim())).collect();
    Ok(format!(
        "\nThis could not be checked: {}. Say so in the same message, in one short line and without a card.",
        points.join("; ")
    ))
}

impl Verify {
    /// Finishes the task; false when somebody has to decide. Where a mistake costs a lot (sign-in,
    /// money, data), a point nobody saw stays the person's.
    pub(super) async fn passed_but_unseen(
        self: &Arc<Self>,
        task: &Task,
        flight: &Panel,
        v: &Verdict,
    ) -> Result<bool, CaptainError> {
        if !most_hold(v) || task.parent_id.is_some() || self.is_careful(task)? {
            return Ok(false);
        }
        let place = self.worktrees.place(&task.id).await?;
        let seen = self.proven.on(Path::new(place.path())).await;
        if proven::tests_failed(&seen) {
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
