//! The repository's own `pre-push` hook refuses finished work (`worktrees/pre_push.rs`). What a hook
//! asks for is mostly the agent's to do (a failed test, a format), and it knows best whether only a
//! person can allow it: so it goes back to the agent with the hook's words.

use captain_core::{RunRole, Task, TaskIntent};
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::landing::STOP_WAIT;
use crate::domains::git::send_back::{SendBack, logged};
use crate::domains::git::worktrees::pre_push::REFUSED;
use crate::run_control::short_id;

/// How often the agent gets it before the person is asked.
const MAX_FIXES: usize = 2;
/// Starts the note of each time.
const BACK_NOTE: &str = "The repository's pre-push hook refused its commits";

fn agent_note(task: &Task, role: RunRole, branch: &str, why: &str) -> String {
    let id = &task.id;
    let hand_over = if role == RunRole::Leader {
        "Mend it here, or add a subtask when it is more than a small change. "
    } else {
        ""
    };
    format!(
        "[capi] Task {} \"{}\" was done, but the repository's pre-push hook refuses to let {branch} go out. Nothing was pushed. The task is open again. The hook said:\n{why}\n\nIf your work is the reason, mend it: this is your job. {hand_over}If the hook cannot run here (a program or an install is missing), set up what the repository needs for it. If it wants somebody's yes, or is wrong, ask the person (`capi ask create`) with its words, and do as they say. Never go round it: no `--no-verify`, no other way to push, no change to the hook unless the task is about it. Then run the task's checks again, log evidence, and hand it over: `capi task set {id} --intent verify --expect-version <version from capi task get>`. Quoll pushes it when it is done, and the hook runs again.",
        short_id(id),
        task.title,
    )
}

impl ShipTrees {
    /// Whether `why` is such a refusal; then its agent or the person was told.
    pub(super) async fn hook_refused(
        &self,
        task: &Task,
        branch: &str,
        why: &str,
    ) -> Result<bool, CaptainError> {
        let Some((_, said)) = why.split_once(REFUSED) else {
            return Ok(false);
        };
        let now = self.store.query(|c| c.task_get(&task.id))?.task.task;
        if now.archived_at.is_none() && now.intent == TaskIntent::Done {
            let tries = logged(&self.store, &task.id)?
                .iter()
                .filter(|t| t.starts_with(&format!("note: {BACK_NOTE}")))
                .count();
            if tries < MAX_FIXES {
                let back = SendBack {
                    rt: &self.rt,
                    store: &self.store,
                    stop_wait: STOP_WAIT,
                };
                let log = format!(
                    "{BACK_NOTE}; sent back to its agent ({} of {MAX_FIXES}): {said}",
                    tries + 1
                );
                let note = agent_note(&now, back.role(&now)?, branch, said);
                match back.send(&now, log, &note).await {
                    Ok(_) => return Ok(true),
                    Err(e) => {
                        tracing::warn!(task = task.id, error = %e, "could not send a task back to its agent");
                    }
                }
            }
        }
        self.ask(
            task,
            &format!(
                "Could not push {branch} to origin: {REFUSED}{said}\nNothing is lost. Do what the hook asks for, then try again, or reopen the task and say what to change."
            ),
        )?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "hook_refused_tests.rs"]
mod tests;
