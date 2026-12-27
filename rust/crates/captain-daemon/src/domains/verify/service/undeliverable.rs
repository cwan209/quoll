//! What no check can mend: the work is sent back to its agent before anything is checked.

use captain_core::{RecordVerdictParams, Run, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::Verify;

impl Verify {
    pub(super) async fn undeliverable(
        &self,
        task: &Task,
        worker: Option<&Run>,
    ) -> Result<Option<Verdict>, CaptainError> {
        let why = match self.off_branch(task).await? {
            Some(why) => why,
            None => match self.too_large(task).await? {
                Some(why) => why,
                None => return Ok(None),
            },
        };
        let verdict = self.record(&RecordVerdictParams {
            task_id: task.id.clone(),
            run_id: worker.map(|w| w.id.clone()),
            verifier_run_id: None,
            stage: VerdictStage::Commands,
            result: VerdictResult::Fail,
            passed: None,
            total: None,
            summary: format!("Nothing was checked: {why}"),
        })?;
        self.lock().in_flight.remove(&task.id);
        self.failed(task, &verdict, worker).await?;
        Ok(Some(verdict))
    }

    async fn too_large(&self, task: &Task) -> Result<Option<String>, CaptainError> {
        let files = self.worktrees.too_large(&task.id).await?;
        Ok((!files.is_empty()).then(|| {
            format!(
                "GitHub refuses a branch with a file over 100 MB in any of its commits, and {} has {}. Take it out of the commits that added it: one more commit that deletes it is not enough. If the task does not need the file in git, add it to .gitignore. If it does, use Git LFS where the repository already does, else ask the person where it shall live.",
                self.worktrees.branch_of(&task.id),
                files.join(", ")
            )
        }))
    }
}
