use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use captain_core::{RunRole, TaskIntent};
use serde_json::json;

use super::super::landing::tests::Setup;
use super::*;
use crate::testkit::sh_git;

fn hook(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A repository with an origin and a hook that asks for `ok.txt`, and keeps what git tells it.
fn with_origin(s: &Setup) -> std::path::PathBuf {
    let hub = s.home.parent().unwrap().join("hub.git");
    sh_git(
        &s.ws,
        &["clone", "-q", "--bare", ".", &hub.to_string_lossy()],
    );
    sh_git(&s.ws, &["remote", "add", "origin", &hub.to_string_lossy()]);
    let seen = s.home.parent().unwrap().join("seen");
    hook(
        &s.ws.join(".git/hooks/pre-push"),
        &format!(
            "echo \"$1 $(pwd)\" >> '{0}'\ncat >> '{0}'\n[ -e ok.txt ] || {{ echo 'Ask the office first.' >&2; exit 1; }}",
            seen.display()
        ),
    );
    seen
}

#[tokio::test]
async fn a_refusal_goes_to_the_agent_and_in_the_end_to_the_person() {
    let s = Setup::new();
    let seen = with_origin(&s);
    let t = s.work("a", "a.txt", "a\n").await;
    let branch = s.wt.branch_of(&t.id);
    let tip = sh_git(&s.ws, &["rev-parse", &branch]);
    s.passed(&t);
    for round in 1..=MAX_FIXES {
        assert!(!s.ship.pushed(&t, &s.ws, &branch).await.unwrap());
        assert_eq!(
            s.ship
                .store
                .query(|c| c.task_get(&t.id))
                .unwrap()
                .task
                .task
                .intent,
            TaskIntent::Todo
        );
        let starts = s.started();
        assert_eq!(starts.len(), round);
        let last = starts.last().unwrap();
        assert_eq!(last.role, RunRole::Worker);
        assert!(
            last.brief.contains("Ask the office first."),
            "{}",
            last.brief
        );
        s.end_runs();
        s.passed(&t);
    }
    assert!(s.asks().is_empty(), "{:?}", s.asks());
    assert!(!s.ship.pushed(&t, &s.ws, &branch).await.unwrap());
    let asks = s.asks();
    assert!(
        asks.len() == 1 && asks[0].contains("Ask the office first."),
        "{asks:?}"
    );
    assert_eq!(sh_git(&s.ws, &["ls-remote", "origin", &branch]), "");

    // As git calls it, in the task's own folder.
    let dir = s.wt.ensure(&t.id).await.unwrap().path;
    let told = std::fs::read_to_string(seen).unwrap();
    let first: Vec<&str> = told.lines().take(2).collect();
    let zero = "0".repeat(40);
    let r#ref = format!("refs/heads/{branch}");
    assert_eq!(
        first,
        [
            format!("origin {dir}"),
            format!("{ref} {} {ref} {zero}", tip.trim())
        ]
    );
}

#[tokio::test]
async fn what_it_lets_through_goes_out_and_is_not_asked_twice() {
    let s = Setup::new();
    let seen = with_origin(&s);
    let t = s.work("a", "ok.txt", "a\n").await;
    let branch = s.wt.branch_of(&t.id);
    let sha = sh_git(&s.ws, &["rev-parse", &branch]);
    for other in ["theirs", "theirs"] {
        let out = s.wt.push_commit(&s.ws, &branch, sha.trim(), other).await;
        assert_eq!(out.code, 0, "{}", out.stderr);
    }
    assert!(s.ship.push_branch(&s.ws, &branch).await.is_ok());
    assert!(s.ship.push_branch(&s.ws, &branch).await.is_ok());
    let told = std::fs::read_to_string(&seen).unwrap();
    assert_eq!(told.lines().count(), 4, "once for each branch: {told}");
    assert!(s.ship.skipped_hook(&s.ws).await.in_pr().is_empty());

    // Agents in a sandbox could have written the hook: it does not run, and that is said.
    let cfg = json!({"agents": {"workerLimits": "sandbox"}});
    std::fs::write(s.home.join("config.json"), cfg.to_string()).unwrap();
    let u = s.work("b", "b.txt", "b\n").await;
    let own = s.wt.branch_of(&u.id);
    assert!(s.ship.push_branch(&s.ws, &own).await.is_ok());
    assert_eq!(std::fs::read_to_string(&seen).unwrap(), told);
    assert!(!s.ship.skipped_hook(&s.ws).await.in_pr().is_empty());
}
