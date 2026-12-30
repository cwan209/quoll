//! The verify commands of a check, run on work that does not move under them.

use std::path::Path;
use std::time::Duration;

use captain_core::domains::tasks::LogParams;
use captain_core::domains::verdicts::RecordVerdictParams;
use captain_core::{Run, Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::super::shell::{CommandResult, Jail, shell_command};
use super::came_back::not_running;
use super::checks::Live;
use super::ports::port_holder;
use super::shell_only::only_in_the_shell;
use super::{Flight, Verify};
use crate::domains::git::land::quoted;
use crate::domains::git::worktrees::{TaskPlace, install_env};

/// How often they run when commits keep coming under them.
const ROUNDS: usize = 3;
/// How often it is looked at whether the check they belong to is still wanted.
const LOOK: Duration = Duration::from_millis(500);

impl Verify {
    /// Up to the first that fails. A commit made while they ran (its worker is not done, or the
    /// person asked for more) was not what they looked at: once more, on the work as it is now.
    /// `None`: commits kept coming. Once the check that began at event `since` was dropped, they
    /// are stopped: a suite nobody waits for took minutes of the machine from the next check.
    pub(super) async fn run_commands(
        &self,
        task_id: &str,
        cwd: &Path,
        live: &Live<'_>,
        since: i64,
    ) -> Result<Option<Vec<CommandResult>>, CaptainError> {
        if live.is_empty() {
            return Ok(Some(Vec::new()));
        }
        self.checks.end_left(task_id).await;
        self.bring_settings(task_id).await;
        let jail: Jail = self.jail(cwd).await;
        for _ in 0..ROUNDS {
            let before = self.worktrees.head(task_id).await?;
            let checked = async {
                self.install_anew(task_id, cwd, &jail).await;
                let mut jail = jail.clone();
                if self.needs_own_server(cwd).await {
                    jail.env.entry("CI".into()).or_insert_with(|| "1".into());
                }
                let before = self.worktrees.left_uncommitted(cwd).await;
                let results = live.run(cwd, self.timeout, &jail, &self.worktrees).await;
                if let Ok(before) = before {
                    self.worktrees.note_made_by_check(cwd, &before).await;
                }
                results
            };
            let mut results = tokio::select! {
                r = checked => r,
                () = self.dropped(task_id, since) => {
                    tracing::info!(task = task_id, "the check was dropped: its commands are stopped");
                    return Ok(Some(Vec::new()));
                }
            };
            if before == self.worktrees.head(task_id).await? || !self.in_commands(task_id, since) {
                self.note_red_before(task_id, cwd, &mut results, since)
                    .await;
                return Ok(Some(results));
            }
            tracing::info!(task = task_id, "a commit came during the verify commands");
        }
        Ok(None)
    }

    /// Installs what the subtasks' merged work needs and the tree's worktree does not have yet. In
    /// the jail of the check, which runs these packages too: the files that steer an install are the
    /// agents' here. A task without subtasks has a worker, who installs what it adds.
    async fn install_anew(&self, task_id: &str, cwd: &Path, jail: &Jail) {
        let split = self.store.query(|c| {
            let near = c.task_nodes_around(&[task_id])?;
            let below = |id: &Option<String>| id.as_deref() == Some(task_id);
            Ok::<_, CaptainError>(near.values().any(|n| below(&n.task.parent_id)))
        });
        if !matches!(split, Ok(true)) {
            return;
        }
        let Ok(TaskPlace::Git { repo, base_sha, .. }) = self.worktrees.place(task_id).await else {
            return;
        };
        let mut jail = jail.clone();
        jail.env.extend(install_env());
        let subs = self.worktrees.stale_submodules(cwd, Path::new(&repo)).await;
        let mut todo: Vec<String> = subs
            .iter()
            .map(|s| format!("git submodule update --init -- {}", quoted(Path::new(s))))
            .collect();
        let installs = self
            .worktrees
            .stale_installs(cwd, Path::new(&repo), &base_sha)
            .await;
        let last = installs.last().cloned();
        let why = if self.worktrees.setup_failed(cwd) {
            "The setup of this worktree had failed"
        } else {
            "The subtasks changed the dependencies"
        };
        todo.extend(installs);
        let mut all_ran = true;
        for install in todo {
            let run = shell_command(&install, cwd, self.timeout, &jail);
            let done = self.worktrees.install_alone(run).await;
            all_ran &= done.ok;
            if all_ran && last.as_ref() == Some(&install) {
                self.worktrees.set_up_again(cwd).await;
            }
            let text = if done.ok {
                format!("{why}: ran `{install}` before the check.")
            } else {
                let why = &done.output;
                format!("`{install}` failed before the check:\n{why}")
            };
            let note = LogParams {
                id: task_id.to_owned(),
                kind: "note".into(),
                text,
            };
            if let Err(e) = self
                .store
                .command_as("system", |c, ctx| c.task_log(ctx, &note))
            {
                tracing::warn!(task = task_id, error = %e, "an install was not noted");
            }
        }
    }

    /// Records how the person's commands ended. The verdict, if one failed: the check is over.
    pub(super) async fn commands_ended(
        &self,
        task: &Task,
        commands: &[String],
        results: &[CommandResult],
        worker: Option<&Run>,
        live: &Live<'_>,
    ) -> Result<Option<Verdict>, CaptainError> {
        let failed = results.iter().find(|r| !r.ok);
        // Before the verdict: whoever hears of it reads them at once.
        if let (Some(_), Some(w)) = (failed, worker) {
            live.keep(&self.rt.config.runs_dir, std::slice::from_ref(&w.id));
        }
        let mut hint = String::new();
        if let Some(f) = failed
            && let Ok(TaskPlace::Git { path, repo, .. }) = self.worktrees.place(&task.id).await
        {
            let (path, repo) = (Path::new(&path), Path::new(&repo));
            let why = match port_holder(&f.output, path).await {
                Some(held) => Some(held),
                None => self.worktrees.missing_setting(path, repo, &f.output).await,
            };
            let why = match why {
                Some(why) => Some(why),
                None => not_running(&f.output).await,
            };
            let why = why.or_else(|| only_in_the_shell(&f.output, self.rt.config.vars()));
            hint = why.map(|w| format!("\n\n{w}")).unwrap_or_default();
        }
        let verdict = self.record(&RecordVerdictParams {
            task_id: task.id.clone(),
            run_id: worker.map(|w| w.id.clone()),
            verifier_run_id: None,
            stage: VerdictStage::Commands,
            result: if failed.is_none() {
                VerdictResult::Pass
            } else {
                VerdictResult::Fail
            },
            passed: None,
            total: None,
            summary: failed.map_or_else(
                || format!("verify commands passed: {}", commands.join(", ")),
                |f| format!("`{}` failed:\n{}{hint}", f.command, f.output),
            ),
        })?;
        if failed.is_none() {
            return Ok(None);
        }
        self.lock().in_flight.remove(&task.id);
        self.failed(task, &verdict, worker).await?;
        Ok(Some(verdict))
    }

    /// Whether the check that began at event `since` is still the task's, and at its commands.
    pub(super) fn in_commands(&self, task_id: &str, since: i64) -> bool {
        matches!(self.lock().in_flight.get(task_id), Some(Flight::Commands(s)) if *s == since)
    }

    pub(super) async fn dropped(&self, task_id: &str, since: i64) {
        while self.in_commands(task_id, since) {
            tokio::time::sleep(LOOK).await;
        }
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod commands_tests;
