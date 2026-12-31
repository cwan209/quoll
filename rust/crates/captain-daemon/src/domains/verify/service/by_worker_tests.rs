use std::path::PathBuf;

use captain_adapters::{Adapter as _, ClaudeCode};
use captain_core::Run;
use serde_json::json;

use super::super::proven::told_in;
use super::super::tests::task;
use super::lines;
use crate::clock::iso_from_ms;
use crate::domains::verify::service::proven::tests::seen;
use crate::testkit::{Harness, commit_file};

/// What the brief tells of `npm run soak`, which the criterion names and the worker ran as `command`.
async fn told(command: &str, ok: bool, changed_after: bool) -> Vec<String> {
    let logs = tempfile::tempdir().unwrap();
    let h = Harness::with_vars(&[("CLAUDE_CONFIG_DIR", logs.path().to_str().unwrap())]).await;
    let id = task(&h).await;
    let s = seen(h, id).await;
    let dir = PathBuf::from(&s.worker.cwd);
    commit_file(&dir, "a.txt", "new\n");
    // What a program counts as written "since" is to the nanosecond, a log to the millisecond.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let at = iso_from_ms(i64::try_from(now.unwrap().as_millis()).unwrap());
    let made = json!({"type": "assistant", "timestamp": at, "message": {"content": [
        {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": command}}]}});
    let ended = json!({"type": "user", "timestamp": at, "message": {"content": [
        {"type": "tool_result", "tool_use_id": "u1", "is_error": !ok, "content": "x"}]}});
    let claude = ClaudeCode::new();
    let session = s.worker.session_ref.as_deref().unwrap();
    let log = &claude.session_log_paths(s.h.rt.config.vars(), &s.worker.cwd, session)[0];
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(log, format!("{made}\n{ended}\n")).unwrap();
    if changed_after {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        commit_file(&dir, "a.txt", "newer\n");
    }
    let worker = Run {
        adapter: claude.id().to_owned(),
        ..s.worker
    };
    let criteria = "1. `npm run soak` ends without an error";
    s.h.domains.verify.ran_by(&worker, criteria, &dir).await
}

#[tokio::test]
async fn what_the_worker_ran_last_is_not_run_again() {
    let ran = told(
        "cd app && npm run  soak > out.log 2>&1; tail out.log",
        true,
        false,
    )
    .await;
    assert_eq!(ran, ["npm run soak"]);
    assert!(told("npm run soak", true, true).await.is_empty(), "changed");
    assert!(
        told("npm run soak", false, false).await.is_empty(),
        "failed"
    );
    assert!(
        told("grep -n 'run soak' package.json", true, false)
            .await
            .is_empty()
    );
}

#[test]
fn the_verdict_counts_what_the_brief_names() {
    let brief = format!(
        "## Checks already run on these files\n\nNone.{}",
        lines(&["npm run soak".into()])
    );
    assert_eq!(told_in(&brief), ["npm run soak"]);
    assert_eq!(lines(&[]), "");
}
