use std::path::PathBuf;

use captain_core::Task;
use serde_json::json;

use super::super::super::EnsuredWorktree;
use super::super::super::tests::{Fx, fx};
use super::*;
use crate::testkit::{commit_file, create, init_repo, sh_git};

struct Subs {
    f: Fx,
    ws: PathBuf,
    /// Where the person's `lib` comes from.
    hub: PathBuf,
    _dir: tempfile::TempDir,
}

/// The person has checked out `lib`, which has a submodule `deep`.
fn subs() -> Subs {
    let f = fx();
    let dir = tempfile::tempdir().unwrap();
    let (hub, deep) = (dir.path().join("hub"), dir.path().join("deep"));
    let add = |to: &Path, from: &Path, name: &str| {
        let args = ["submodule", "add", "-q", from.to_str().unwrap(), name];
        sh_git(to, &[&LOCAL[..], &args].concat());
        sh_git(to, &["commit", "-q", "-m", "add"]);
    };
    for r in [&hub, &deep] {
        init_repo(r);
    }
    commit_file(&deep, "deep.txt", "d");
    add(&hub, &deep, "deep");
    let ws = f.tmp.path().join("ws");
    add(&ws, &hub, "lib");
    let args = ["submodule", "update", "-q", "--init", "--recursive"];
    sh_git(&ws, &[&LOCAL[..], &args].concat());
    Subs {
        f,
        ws,
        hub,
        _dir: dir,
    }
}

async fn start(s: &Subs) -> (Task, EnsuredWorktree) {
    let t = create(&s.f.store, json!({"title": "t"}));
    let w = s.f.wt.ensure(&t.id).await.unwrap();
    (t, w)
}

#[tokio::test]
async fn a_new_worktree_has_the_persons_submodules() {
    let s = subs();
    // Work of the person's own in there, which no task is to answer for.
    let theirs = s.ws.join("lib");
    sh_git(&theirs, &["checkout", "-q", "-b", "mine"]);
    commit_file(&theirs, "mine.txt", "m");
    // No network, no login: the real place is not asked.
    let away = s.hub.with_file_name("away");
    std::fs::rename(&s.hub, &away).unwrap();
    let (t, w) = start(&s).await;
    let p = Path::new(&w.path);
    assert!(p.join("lib/deep/deep.txt").exists());
    assert!(!p.join("lib/mine.txt").exists());
    assert_eq!(sh_git(p, &["status", "--porcelain"]), "");
    let url = sh_git(&p.join("lib"), &["remote", "get-url", "origin"]);
    assert_eq!(url.trim(), s.hub.to_str().unwrap());
    let state = s.f.wt.inspect(&t.id).await.unwrap();
    s.f.wt.remove_subtree(&state).await.unwrap();
    assert!(!p.exists(), "nothing in it was held for unpushed work");
}

#[tokio::test]
async fn one_the_person_does_not_use_stays_empty() {
    let s = subs();
    sh_git(&s.ws, &["submodule", "deinit", "-q", "-f", "lib"]);
    let (_, w) = start(&s).await;
    let p = Path::new(&w.path);
    assert!(is_empty(&p.join("lib")));
    assert!(s.f.wt.stale_submodules(p, &s.ws).await.is_empty());
}

#[tokio::test]
async fn merged_work_that_moves_one_makes_it_stale() {
    let s = subs();
    let (_, w) = start(&s).await;
    let p = Path::new(&w.path);
    let stale = async || s.f.wt.stale_submodules(p, &s.ws).await;
    assert!(stale().await.is_empty());
    commit_file(&s.hub, "new.txt", "n");
    let new = sh_git(&s.hub, &["rev-parse", "HEAD"]);
    let entry = format!("160000,{},lib", new.trim());
    sh_git(p, &["update-index", "--cacheinfo", &entry]);
    sh_git(p, &["commit", "-q", "-m", "bump"]);
    assert_eq!(stale().await, ["lib"]);
    // A commit that is only there would be lost.
    commit_file(&p.join("lib"), "own.txt", "o");
    assert!(stale().await.is_empty());
}

/// Killed in the middle, at each step: the next daemon sets the worktree up again.
#[tokio::test]
async fn one_that_was_cut_off_is_made_again() {
    let s = subs();
    let (_, w) = start(&s).await;
    let p = Path::new(&w.path);
    let lib = p.join("lib");
    let git_dir = sh_git(&lib, &["rev-parse", "--absolute-git-dir"]);
    let git_dir = Path::new(git_dir.trim());
    let copy = sh_git(&s.ws.join("lib"), &["rev-parse", "--absolute-git-dir"]);
    let from_copy = || sh_git(&lib, &["remote", "set-url", "origin", copy.trim()]);
    let whole = async |step: &str| {
        s.f.wt.fill_submodules(p, &s.ws).await;
        assert_eq!(sh_git(p, &["status", "--porcelain"]), "", "{step}");
        assert!(lib.join("deep/deep.txt").exists(), "{step}");
        let url = sh_git(&lib, &["remote", "get-url", "origin"]);
        assert_eq!(url.trim(), s.hub.to_str().unwrap(), "{step}");
    };
    // The files are there, and not all of them.
    from_copy();
    std::fs::remove_file(lib.join("README.md")).unwrap();
    std::fs::write(git_dir.join("index.lock"), "").unwrap();
    whole("checkout").await;
    // A repository that is hardly begun, and an empty folder.
    std::fs::remove_dir_all(&lib).unwrap();
    std::fs::create_dir(&lib).unwrap();
    std::fs::remove_file(git_dir.join("HEAD")).unwrap();
    whole("clone").await;
    // The outer one is done, the inner one not.
    std::fs::remove_dir_all(lib.join("deep")).unwrap();
    std::fs::create_dir(lib.join("deep")).unwrap();
    whole("nested").await;
    // One that is done is left alone.
    commit_file(&lib, "work.txt", "w");
    s.f.wt.fill_submodules(p, &s.ws).await;
    assert!(lib.join("work.txt").exists());
}
