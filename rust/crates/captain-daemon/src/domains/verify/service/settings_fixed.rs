//! Checks that could not run because `config.json` could not be used run once it can again. Each
//! left a card that waited for the person, who had to start every one of them after correcting one
//! file; an editor that empties the file for a moment while it saves left such cards too (LD76,
//! 12/24).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use captain_core::domains::tasks::LogParams;
use captain_core::{AskKind, AskListParams, AskState, Run, RunState};

use super::Verify;
use super::repo_back::Away;
use crate::domains::git::worktrees::{INCLUDE_LIST, TaskPlace};
use crate::domains::workspace_config::{self, UNUSABLE};

const EVERY: Duration = Duration::from_secs(3);

impl Verify {
    /// Looks at the file until the daemon stops, and at the cards only when it changed.
    pub(super) fn watch_settings(self: Arc<Self>) {
        tokio::spawn(async move {
            let mut seen = None;
            let mut lacked = HashSet::new();
            let mut without_repo = Away::default();
            loop {
                let now = self.settings_changed_at();
                if seen != Some(now) {
                    seen = Some(now);
                    self.check_with_settings().await;
                }
                self.check_with_files().await;
                self.check_what_came_back(&mut lacked).await;
                self.check_with_repo(&mut without_repo).await;
                tokio::select! {
                    () = self.rt.shutdown.cancelled() => return,
                    () = tokio::time::sleep(EVERY) => {}
                }
            }
        });
    }

    /// `None`: there is no file, which is fine too.
    fn settings_changed_at(&self) -> Option<(SystemTime, u64)> {
        let m = std::fs::metadata(self.rt.config.home.join("config.json")).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    pub(super) async fn check_with_settings(self: &Arc<Self>) {
        if workspace_config::load(&self.rt.config.home)
            .usable("verify")
            .is_err()
        {
            return;
        }
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = match self.store.query(|c| c.ask_all(&p)) {
            Ok(open) => open,
            Err(e) => {
                tracing::warn!(error = %e, "could not look for checks that waited for the settings");
                return;
            }
        };
        for a in open {
            let Some(task) = a.task_id.as_deref().filter(|_| waited_for_settings(&a)) else {
                continue;
            };
            // Another failure is a card of its own.
            if let Err(e) = self.verify_or_tell(task, "settings").await {
                tracing::warn!(task, error = %e, "the check still cannot run");
            }
        }
    }
}

impl Verify {
    /// Copies the files git ignores that the person lists by now; whether there were any.
    pub(super) async fn bring_settings(&self, task_id: &str) -> bool {
        let Ok(TaskPlace::Git { path, repo, .. }) = self.worktrees.place(task_id).await else {
            return false;
        };
        let (path, repo) = (Path::new(&path), Path::new(&repo));
        let text = match self.worktrees.copy_included(path, repo).await {
            Ok(Some(text)) => text,
            Ok(None) => return false,
            Err(e) => {
                tracing::warn!(task = task_id, error = e, "settings not brought");
                return false;
            }
        };
        let note = LogParams {
            id: task_id.to_owned(),
            kind: "note".into(),
            text: format!("Before a check: {text}"),
        };
        let noted = self
            .store
            .command_as("system", |c, ctx| c.task_log(ctx, &note));
        if let Err(e) = noted {
            tracing::warn!(task = task_id, error = %e, "copied settings were not noted");
        }
        true
    }

    /// A check failed for want of such a file, and now it is there: that is all the card asked for.
    async fn check_with_files(self: &Arc<Self>) {
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = self.store.query(|c| c.ask_all(&p)).unwrap_or_default();
        for a in open
            .iter()
            .filter(|a| a.kind == AskKind::VerifyFail && a.body.contains(INCLUDE_LIST))
        {
            let Some(task) = a.task_id.as_deref() else {
                continue;
            };
            // Its worker is on it, and hands it over for a check of its own.
            let busy = |w: Option<Run>| w.is_some_and(|w| w.state == RunState::Working);
            if self.worker_of(task).map_or(true, busy) || !self.bring_settings(task).await {
                continue;
            }
            if let Err(e) = self.verify_or_tell(task, "a settings file").await {
                tracing::warn!(task, error = %e, "the check still cannot run");
            }
        }
    }
}

fn waited_for_settings(a: &captain_core::Ask) -> bool {
    super::not_checked::is_ours(a) && a.body.contains(UNUSABLE)
}
