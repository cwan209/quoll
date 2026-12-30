use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::testkit::{Harness, commit_file, sh_git};

const NAME: &str = "github.com/acme/app";

struct World {
    h: Harness,
    /// The person's clone, on a branch of their own.
    ws: PathBuf,
    /// What GitHub has.
    hub: PathBuf,
    _tmp: tempfile::TempDir,
}

/// A colleague's PR 7: one file changed, one new, while main went on.
async fn world() -> World {
    let h = Harness::new(true).await;
    let ws = h.ws.clone();
    let tmp = tempfile::tempdir().unwrap();
    let hub = tmp.path().join("hub.git");
    let at = hub.to_str().unwrap().to_owned();
    sh_git(&ws, &["clone", "-q", "--bare", ".", &at]);
    let theirs = tmp.path().join("theirs");
    sh_git(&ws, &["clone", "-q", &at, theirs.to_str().unwrap()]);
    commit_file(&theirs, "README.md", "hello\nmore\n");
    commit_file(&theirs, "new.go", "package b\n");
    sh_git(&theirs, &["push", "-q", "origin", "HEAD:refs/pull/7/head"]);
    sh_git(&theirs, &["reset", "-q", "--hard", "HEAD~2"]);
    commit_file(&theirs, "other.go", "package c\n");
    sh_git(&theirs, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let url = "https://github.com/acme/app.git";
    sh_git(&ws, &["remote", "add", "upstream", url]);
    sh_git(&ws, &["config", &format!("url.{at}.insteadOf"), url]);
    World {
        h,
        ws,
        hub,
        _tmp: tmp,
    }
}

fn pr(merged: Option<&str>) -> Pr {
    serde_json::from_value(json!({
        "base": {"ref": "main", "sha": "0".repeat(40)},
        "merged": merged.is_some(), "merge_commit_sha": merged,
    }))
    .unwrap()
}

impl World {
    async fn show(&self, pr: &Pr) -> Value {
        let code = &self.h.domains.code;
        let (dir, remote) = code.clone_of(NAME, None).await.unwrap();
        assert_eq!(remote, "upstream");
        let out = code.show_pr(&dir, &remote, NAME, 7, pr).await.unwrap();
        serde_json::to_value(out).unwrap()
    }
}

fn changed(copy: &Value) -> Vec<String> {
    let dir = Path::new(copy["path"].as_str().unwrap());
    let out = sh_git(dir, &["status", "--porcelain", "-uall"]);
    let mut all: Vec<String> = out.lines().map(|l| l.trim().to_owned()).collect();
    all.sort();
    all
}

#[tokio::test]
async fn a_colleagues_pr_is_uncommitted_in_a_copy_and_the_clone_stays_as_it_is() {
    let w = world().await;
    let all = || sh_git(&w.ws, &["for-each-ref"]);
    let before = (all(), sh_git(&w.ws, &["status", "--porcelain", "-b"]));
    let out = w.show(&pr(None)).await;
    // Not what main did meanwhile.
    assert_eq!(changed(&out), ["A new.go", "M README.md"]);
    assert_eq!((&out["files"], &out["taskId"]), (&json!(2), &Value::Null));
    assert!(out["path"].as_str().unwrap().ends_with("/app-7"), "{out}");
    let after = (all(), sh_git(&w.ws, &["status", "--porcelain", "-b"]));
    assert_eq!(after, before);
    assert!(!w.ws.join(".git/FETCH_HEAD").exists());
    // Again: the same folder.
    assert_eq!(w.show(&pr(None)).await["path"], out["path"]);
}

#[tokio::test]
async fn a_merged_pr_still_shows_what_it_changed() {
    let w = world().await;
    let mine = w.hub.with_file_name("merge");
    let (hub, at) = (w.hub.to_str().unwrap(), mine.to_str().unwrap());
    sh_git(&w.ws, &["clone", "-q", hub, at]);
    sh_git(&mine, &["fetch", "-q", "origin", "refs/pull/7/head"]);
    sh_git(&mine, &["merge", "-q", "--no-ff", "-m", "m", "FETCH_HEAD"]);
    sh_git(&mine, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let merge = sh_git(&mine, &["rev-parse", "HEAD"]);
    let out = w.show(&pr(Some(merge.trim()))).await;
    assert_eq!(changed(&out), ["A new.go", "M README.md"]);
}

/// Exploratory test, 12/30: only the last commit was shown.
#[tokio::test]
async fn a_pr_that_was_pushed_to_main_itself_shows_all_its_commits() {
    let w = world().await;
    let mine = w.hub.with_file_name("push");
    let (hub, at) = (w.hub.to_str().unwrap(), mine.to_str().unwrap());
    sh_git(&w.ws, &["clone", "-q", hub, at]);
    let before = sh_git(&mine, &["rev-parse", "HEAD"]);
    commit_file(&mine, "one.go", "package a\n");
    commit_file(&mine, "two.go", "package a\n");
    let head = sh_git(&mine, &["rev-parse", "HEAD"]);
    sh_git(&mine, &["push", "-qf", "origin", "HEAD:refs/pull/7/head"]);
    sh_git(&mine, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let mut merged = pr(Some(head.trim()));
    before.trim().clone_into(&mut merged.base.sha);
    let out = w.show(&merged).await;
    assert_eq!(changed(&out), ["A one.go", "A two.go"]);
}

#[tokio::test]
async fn a_clone_is_known_by_its_remote() {
    let w = world().await;
    let code = &w.h.domains.code;
    let not = code.clone_of("github.com/acme/else", None).await;
    let not = not.unwrap_err();
    assert_eq!(not.code(), ErrorCode::NotFound);
    assert!(not.body.hint.unwrap().contains("--repo"));
    let linked = w.hub.with_file_name("linked");
    let at = linked.to_str().unwrap();
    sh_git(&w.ws, &["worktree", "add", "-q", "--detach", at]);
    let (dir, _) = code.clone_of(NAME, Some(at)).await.unwrap();
    assert_eq!(dir, fs::canonicalize(&w.ws).unwrap());
}

#[test]
fn the_address_of_a_pr_names_the_repository_and_the_number() {
    assert_eq!(
        parts("https://git.acme.dev/a/b/pull/12/files#diff"),
        Some(("git.acme.dev/a/b", 12))
    );
    for no in [
        "https://github.com/a/pull/1",
        "https://github.com/a/b/pull/x",
        "http://github.com/a/b/pull/1",
        "12",
    ] {
        assert_eq!(parts(no), None, "{no}");
    }
}
