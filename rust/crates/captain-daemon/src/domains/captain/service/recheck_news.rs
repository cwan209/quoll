//! The person was told that a task is done, and what Captain merged into its PR since then broke it
//! (`git/ship/recheck.rs`): they hear it before they merge, or that what they merged is broken.

use serde_json::Value;

use super::Captain;
use crate::domains::git::ship::recheck::{BROKEN, FAULTY, LANDED, TOO_LATE};

impl Captain {
    pub(super) fn broken_news(&self, task_id: &str, event: &Value) -> Option<String> {
        let text = event.pointer("/payload/text").and_then(Value::as_str)?;
        let on_tests = text.starts_with(&format!("It {FAULTY}"));
        if !on_tests && !text.starts_with(&format!("It {BROKEN}")) {
            return None;
        }
        let task = self.store.query(|c| c.task_get(task_id)).ok()?.task.task;
        let what = self.task_ref(&task.id, &task.title);
        if on_tests {
            return Some(faulty(&what, text));
        }
        if text.contains(TOO_LATE) {
            return Some(format!(
                "The PR of task {what} {BROKEN}: Quoll had merged other work into it after its check. The PR is merged already, so the default branch fails the same way. Its agent mends that now and it comes as a new PR. Tell the person once with `capi captain say`, in one sentence."
            ));
        }
        Some(format!(
            "The PR of task {what} {BROKEN}: Quoll had merged other work into it after its check. Its agent mends that now. If you told the person that this task is done or can be merged, say so in your list of PRs (`capi captain say --pr-list`): not to merge this one yet, it is being mended. Else no reply is needed."
        ))
    }
}

/// Found by the check that came after a task was done on its tests. Merged already, the person can do
/// nothing about it but wait: they hear it once, when it is mended.
fn faulty(what: &str, text: &str) -> String {
    let found = format!(
        "Task {what} was done on its tests, and the check afterwards found a fault they do not show (`capi task get` has it). Its agent mends that now."
    );
    if text.contains(TOO_LATE) || text.contains(LANDED) {
        return format!(
            "{found} It is on the default branch already. Say nothing now. When you hear that it is done again, tell the person in one short line what was wrong and that it is mended."
        );
    }
    format!(
        "{found} If you told the person that this task is done or can be merged, say so in your list of PRs (`capi captain say --pr-list`): not to merge this one yet, it is being mended. Else no reply is needed."
    )
}
