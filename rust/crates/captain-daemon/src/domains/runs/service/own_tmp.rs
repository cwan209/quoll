//! The temporary directory of a run ([`run_tmp`]): given at its start, removed when it is not needed.

use std::path::Path;

use captain_adapters::SpawnSpec;
use captain_core::{Core, Run, TaskIntent};

use super::{Runs, lock};
use crate::clock::ms_from_iso;
use crate::domains::run_tmp::{self, Need};

const HOUR_MS: i64 = 60 * 60 * 1000;
/// Between two looks at what test runs left: a suite may leave gigabytes every few minutes.
const TEST_RUNS_MS: i64 = 5 * 60 * 1000;
/// A finished task is often spoken to again in the days after, and then its files are of use.
const KEEP_MS: i64 = 7 * 24 * HOUR_MS;

fn need(run: &Run, finished: bool, now_ms: i64) -> Need {
    // An end that cannot be read is no reason to delete.
    let end = run.ended_at.as_deref().and_then(ms_from_iso);
    match end.filter(|_| !run.state.is_live()) {
        Some(end) if now_ms - end >= KEEP_MS => Need::Nothing,
        Some(end) if now_ms - end >= HOUR_MS && finished => Need::Sources,
        Some(end) if now_ms - end >= HOUR_MS => Need::Small,
        _ => Need::All,
    }
}

impl Runs {
    /// Without one the run still works, in the directory all of Claude's sessions share.
    pub(super) fn own_tmp(&self, id: &str, resumed: Option<&str>) -> Option<String> {
        run_tmp::give(&self.opts.tmp_root, &self.opts.runs_dir, id, resumed)
            .inspect_err(
                |e| tracing::warn!(run = id, error = %e, "no temporary directory of its own"),
            )
            .ok()
            .map(|d| d.display().to_string())
    }

    /// Commands of the agent make their temporary files in its own directory.
    pub(super) fn commands_use_own_tmp(&self, spec: &mut SpawnSpec) {
        let tmp = spec.tmp_dir.as_deref().map(Path::new);
        let Some(dir) = tmp.and_then(run_tmp::of_commands) else {
            return;
        };
        spec.host_env
            .insert("TMPDIR".into(), dir.display().to_string());
        if !cfg!(target_os = "macos") {
            return;
        }
        match run_tmp::dir_with_mktemp(&self.opts.home) {
            Ok(bin) => {
                if let Some(path) = spec.host_env.get_mut("PATH") {
                    *path = format!("{}:{path}", bin.display());
                }
            }
            Err(e) => tracing::warn!(error = %e, "agents use the system's mktemp"),
        }
    }

    /// Once an hour, removes the directories of runs that ended a week ago, and the huge files
    /// of those that ended an hour ago; what they installed or built there too, once the task is
    /// finished. More often, what older test runs left.
    pub fn sweep_tmp(&self) {
        let now = self.rt.clock.now_ms();
        let all = {
            let mut st = lock(&self.st);
            let due = |at: Option<i64>, every: i64| at.is_none_or(|t| now - t >= every);
            if !due(st.test_runs_swept_at, TEST_RUNS_MS) {
                return;
            }
            st.test_runs_swept_at = Some(now);
            let all = due(st.tmp_swept_at, HOUR_MS);
            if all {
                st.tmp_swept_at = Some(now);
            }
            all
        };
        let (store, runs_dir) = (self.store.clone(), self.opts.runs_dir.clone());
        tokio::task::spawn_blocking(move || {
            run_tmp::sweep_test_runs(&runs_dir);
            if !all {
                return;
            }
            run_tmp::sweep(&runs_dir, |id| {
                let of = |c: &Core| {
                    let run = c.run_get(id)?.run;
                    let finished = match &run.task_id {
                        Some(t) => matches!(
                            c.task_row(t)?.intent,
                            TaskIntent::Done | TaskIntent::Cancelled
                        ),
                        None => false,
                    };
                    Ok(need(&run, finished, now))
                };
                store.query(of).unwrap_or(Need::All)
            });
        });
    }
}
