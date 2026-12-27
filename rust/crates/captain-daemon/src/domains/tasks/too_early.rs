//! A closing task that started from the others' first commits hands over once they are done.

use std::collections::HashSet;
use std::sync::Arc;

use captain_adapters::Origin;
use captain_core::domains::runs::RunListParams;
use captain_core::{Core, Run, RunRole, TaskIntent};
use captain_protocol::{CaptainError, ErrorCode, Role};
use serde_json::Value;

use super::Tasks;
use super::reworded::START_POLL;
use crate::caller::Caller;
use crate::events::Committed;

/// The tasks whose rest was still to come when last looked.
pub(super) type Waiting = tokio::sync::Mutex<HashSet<String>>;

/// Whether `batch` changes who waits for what, and whether it takes a task or a wait away. Those
/// that finish or are cancelled have a word of their own (`redone.rs`).
fn changes(batch: &Committed) -> Option<bool> {
    let kinds = batch.0.iter().filter_map(|e| {
        let kind = e.json.get("type").and_then(Value::as_str)?;
        let intent = |side: &str| e.json.pointer(&format!("/payload/{side}/intent"));
        match kind {
            "task.deps_changed" | "task.archived" | "task.deleted" => Some(true),
            "task.updated" if intent("before") != intent("after") => Some(false),
            _ => None,
        }
    });
    kinds.reduce(|a, b| a || b)
}

fn at_work(c: &Core, task: &str) -> Result<Vec<Run>, CaptainError> {
    let now = c.task_row(task)?;
    if now.intent != TaskIntent::Todo || now.archived_at.is_some() {
        return Ok(Vec::new());
    }
    let p = RunListParams {
        task_id: Some(task.to_owned()),
        limit: Some(50),
        ..RunListParams::default()
    };
    let mut runs = c.run_list(&p)?.items;
    runs.retain(|r| r.role == RunRole::Worker && r.trial_id.is_none() && !r.state.is_terminal());
    Ok(runs)
}

impl Tasks {
    /// Bus listener, under the store lock: only reads the batch. An agent that waits for the rest is
    /// told when a task is done; the last one archived, deleted or no longer waited for said nothing,
    /// and it sat there for good (exploratory test, 12/26).
    pub(super) fn on_rest_gone(self: &Arc<Self>, batch: &Committed) {
        if let Some(gone) = changes(batch) {
            let me = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(e) = me.look_at_rests(gone).await {
                    tracing::warn!(error = %e, "could not tell who waits for the rest of others' work");
                }
            });
        }
    }

    pub(super) async fn look_at_rests(self: &Arc<Self>, gone: bool) -> Result<(), CaptainError> {
        let mut waiting = self.waiting.lock().await;
        let now = self.store.query(Core::tasks_with_rest)?;
        let before = std::mem::replace(&mut *waiting, now.into_iter().collect());
        if !gone {
            return Ok(());
        }
        for id in before.into_iter().filter(|id| !waiting.contains(id)) {
            let me = Arc::clone(self);
            tokio::spawn(async move {
                if let Err(e) = me.tell_nothing_more_comes(&id).await {
                    tracing::warn!(task = id, error = %e, "could not tell that nothing more comes");
                }
            });
        }
        Ok(())
    }

    async fn tell_nothing_more_comes(&self, id: &str) -> Result<(), CaptainError> {
        let rc = self.rt.run_control();
        // Its agent may have read that more comes, and cannot hear anything yet.
        while rc.is_preparing(id) && !self.rt.shutdown.is_cancelled() {
            tokio::time::sleep(START_POLL).await;
        }
        // Deleted itself, maybe.
        let runs = self.store.query(|c| at_work(c, id)).unwrap_or_default();
        for run in runs {
            let text = "[capi] Nothing more comes of the tasks yours builds on: what was still open there was archived or deleted, or yours no longer waits for it. Go on with what is on your branch, and say what is missing when you hand over.";
            rc.send_to_run(&run.id, text, Origin::System).await?;
        }
        Ok(())
    }

    /// The word that one of them is done reaches an agent only when its step is over. One that handed
    /// over with that step had the whole checked without the last work of the others, and read
    /// "merge it" and "change no file" side by side (exploratory test, 12/27).
    pub(super) async fn refuse_without_the_rest(
        &self,
        caller: &Caller,
        task_ref: &str,
        to: Option<TaskIntent>,
    ) -> Result<(), CaptainError> {
        if !hands_over(caller, to) {
            return Ok(());
        }
        let task = self.store.query(|c| c.task_get(task_ref))?.task.task;
        if task.intent != TaskIntent::Todo {
            return Ok(());
        }
        let missing = match self.worktrees.rest_not_here(&task.id).await {
            Ok(missing) => missing,
            // Not a reason to keep its work.
            Err(e) => {
                tracing::warn!(task = task.id, error = %e, "could not see what a branch lacks");
                return Ok(());
            }
        };
        if missing.is_empty() {
            return Ok(());
        }
        let (titles, branches): (Vec<String>, Vec<String>) = missing
            .into_iter()
            .map(|(title, branch)| (format!("\"{title}\""), branch))
            .unzip();
        let merges: Vec<String> = (branches.iter())
            .map(|b| format!("`git merge --no-edit {b}`"))
            .collect();
        Err(CaptainError::new(
            ErrorCode::Conflict,
            format!(
                "not handed over yet: this task builds on work that was finished after you started, and your branch does not have the last of it: {}",
                titles.join(", ")
            ),
        )
        .with_hint(format!(
            "run {}, change what no longer fits, look at the whole once more, then hand over again",
            merges.join(", ")
        )))
    }
}

/// Whether the task's worker hands it over with this.
fn hands_over(caller: &Caller, to: Option<TaskIntent>) -> bool {
    let worker = (caller.run.as_ref()).is_some_and(|r| r.role == Role::Worker);
    worker && matches!(to, Some(TaskIntent::Verify | TaskIntent::Done))
}

/// Refuses it to the task's worker. The person and the leader may still take it as it is.
pub(super) fn refuse(
    c: &Core,
    caller: &Caller,
    task_ref: &str,
    to: Option<TaskIntent>,
) -> Result<(), CaptainError> {
    if !hands_over(caller, to) {
        return Ok(());
    }
    let task = c.task_get(task_ref)?.task.task;
    let open = c.task_too_early(&task.id)?;
    if open.is_empty() || task.intent != TaskIntent::Todo {
        return Ok(());
    }
    let open: Vec<String> = open.iter().map(|t| format!("\"{t}\"")).collect();
    Err(CaptainError::new(
        ErrorCode::Conflict,
        format!(
            "too early to hand over: this task builds on work that is not finished: {}",
            open.join(", ")
        ),
    )
    .with_hint(
        "commit what you have, do what does not need the rest, then end your turn. You are told when each of them is done; look at the finished whole then, and hand over",
    ))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use captain_core::domains::tasks::HandedOnParams;
    use serde_json::json;

    use super::*;
    use crate::domain::CallOptions;
    use crate::testkit::{Harness, RunCall, commit_file, live_run, queued_run, set_intent, sh_git};

    struct Site {
        h: Harness,
        engine: String,
        close: String,
        worker: String,
    }

    /// "Close" builds on what the unfinished "Engine" handed on, and has a worker,
    /// whose process is not started yet when `queued`.
    async fn site(queued: bool) -> Site {
        let h = Harness::new(true).await;
        let task = async |title: &str, parent: Option<&str>| {
            let mut p = json!({"title": title, "brief": "b", "acceptance": "- a"});
            if let Some(parent) = parent {
                p["parentId"] = json!(parent);
            }
            let made = h.ok("task.create", p).await;
            made["task"]["id"].as_str().unwrap().to_owned()
        };
        let root = task("Site", None).await;
        let engine = task("Engine", Some(&root)).await;
        let close = task("Close", Some(&root)).await;
        let dep = json!({"blockerId": engine, "blockedId": close});
        h.ok("task.addDep", dep).await;
        let p = HandedOnParams {
            id: engine.clone(),
            to: vec![close.clone()],
        };
        h.store
            .command_as("system", |c, ctx| c.task_handed_on(ctx, &p))
            .unwrap();
        let run = if queued { queued_run } else { live_run };
        let worker = run(&h.store, Some(&close), RunRole::Worker).id;
        h.domains.tasks.look_at_rests(false).await.unwrap();
        Site {
            h,
            engine,
            close,
            worker,
        }
    }

    impl Site {
        fn hand_over(&self, by: RunRole, to: &str) -> (Caller, serde_json::Value) {
            let v = (self.h.store)
                .query(|c| c.task_row(&self.close))
                .unwrap()
                .version;
            let p = json!({"id": self.close, "expectVersion": v, "patch": {"intent": to}});
            (self.h.agent(by, Some(&self.close)), p)
        }

        fn told(&self) -> usize {
            let calls = self.h.runs.calls().into_iter();
            let ours = |c: &RunCall| matches!(c, RunCall::Send(to, t) if *to == self.worker && t.contains("Nothing more comes"));
            calls.filter(ours).count()
        }
    }

    #[tokio::test]
    async fn its_worker_hands_over_once_the_rest_is_there() {
        let s = site(false).await;
        for to in ["verify", "done"] {
            let (who, p) = s.hand_over(RunRole::Worker, to);
            let no =
                s.h.call_as(&who, "task.update", p, CallOptions::default())
                    .await
                    .unwrap_err();
            assert_eq!(no.code, ErrorCode::Conflict);
            assert!(no.message.contains("\"Engine\""), "{no:?}");
        }
        let (_, p) = s.hand_over(RunRole::Worker, "verify");
        s.h.ok("task.update", p).await; // The person may.
    }

    /// Exploratory 12/27: it handed over before it heard that the last one was done.
    #[tokio::test]
    async fn its_worker_hands_over_once_the_rest_is_on_its_branch() {
        let s = site(false).await;
        let at = async |id: &str| s.h.domains.worktrees.ensure(id).await.unwrap().path;
        let (engine, close) = (at(&s.engine).await, at(&s.close).await);
        commit_file(Path::new(&engine), "engine.txt", "1");
        set_intent(&s.h.store, &s.engine, TaskIntent::Done);
        let (who, p) = s.hand_over(RunRole::Worker, "verify");
        let hand_over = async || {
            let opts = CallOptions::default();
            s.h.call_as(&who, "task.update", p.clone(), opts).await
        };
        let no = hand_over().await.unwrap_err();
        assert_eq!(no.code, ErrorCode::Conflict);
        assert!(no.message.contains("\"Engine\""), "{no:?}");
        let merge = format!(
            "git merge --no-edit {}",
            s.h.domains.worktrees.branch_of(&s.engine)
        );
        assert!(no.hint.unwrap().contains(&format!("`{merge}`")));
        sh_git(
            Path::new(&close),
            &merge.split(' ').skip(1).collect::<Vec<_>>(),
        );
        hand_over().await.unwrap();
    }

    #[tokio::test]
    async fn it_is_told_when_the_last_one_goes_away() {
        for (how, queued) in [
            ("task.archive", false),
            ("task.removeDep", false),
            ("task.archive", true),
        ] {
            let s = site(queued).await;
            let p = if how == "task.archive" {
                json!({"id": s.engine})
            } else {
                json!({"blockerId": s.engine, "blockedId": s.close})
            };
            s.h.ok(how, p).await;
            for _ in 0..200 {
                if s.told() > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(s.told(), 1, "{how} {queued}");
            let (who, p) = s.hand_over(RunRole::Worker, "verify");
            s.h.call_as(&who, "task.update", p, CallOptions::default())
                .await
                .unwrap();
        }
    }
}
