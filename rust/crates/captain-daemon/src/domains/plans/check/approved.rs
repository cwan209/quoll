//! A plan approved while its check still reads it. Approval used to be refused until the check had
//! reported, minutes later (benchmark 12/21: the findings landed on a plan already running). The person
//! decides when a plan is good enough (Luke 12/31), so the check ends instead, and its findings with it.

use std::sync::Arc;

use captain_core::TaskPhase;

use super::{Check, PlanCheck, count};
use crate::events::Committed;

impl PlanCheck {
    pub(super) fn on_committed(self: &Arc<Self>, batch: &Committed) {
        let changed: Vec<String> = {
            let st = self.lock();
            let of_draft = |id: &str| {
                st.by_run
                    .values()
                    .any(|c| c.phase == TaskPhase::Draft && c.task_id == id)
            };
            let tasks = batch.0.iter().filter(|e| e.entity == "task");
            tasks
                .map(|e| e.entity_id.clone())
                .filter(|id| of_draft(id))
                .collect()
        };
        if changed.is_empty() {
            return;
        }
        // Not here: the store is still busy with the command that this is the news of.
        let me = Arc::clone(self);
        tokio::spawn(async move {
            for id in changed {
                me.end_if_approved(&id);
            }
        });
    }

    /// Ends the check of `task_id` when it began on a draft that is approved by now.
    pub(super) fn end_if_approved(self: &Arc<Self>, task_id: &str) {
        let now = self.store.query(|c| c.task_get(task_id));
        if !now.is_ok_and(|t| t.task.task.phase == TaskPhase::Approved) {
            return;
        }
        let over: Vec<Check> = {
            let mut st = self.lock();
            let runs: Vec<String> = st
                .by_run
                .values()
                .filter(|c| c.phase == TaskPhase::Draft && !c.done && c.task_id == task_id)
                .map(|c| c.run_id.clone())
                .collect();
            runs.iter().filter_map(|r| st.by_run.remove(r)).collect()
        };
        for check in over {
            self.saved.forget(&check.task_id);
            self.note(
                &check.task_id,
                &format!(
                    "plan approved while its check was running: the check was stopped, {} so far",
                    count(check.findings)
                ),
            );
            let me = Arc::clone(self);
            tokio::spawn(async move { me.stop_quietly(&check.run_id).await });
        }
    }
}

#[cfg(test)]
#[path = "approved_tests.rs"]
mod tests;
