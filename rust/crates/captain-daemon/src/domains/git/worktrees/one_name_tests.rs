use std::path::{Path, PathBuf};

use captain_core::TaskIntent;
use serde_json::json;

use super::ONE_NAME;
use crate::domains::git::worktrees::tests::{Fx, fx};
use crate::testkit::{commit_file, create, set_intent, sh_git};

/// A subtask of `root`, and its worktree.
async fn child(f: &Fx, root: &str) -> (String, PathBuf) {
    let t = create(&f.store, json!({"title": "part", "parentId": root}));
    let at = f.wt.ensure(&t.id).await.unwrap().path;
    (t.id, at.into())
}

fn rename(at: &Path, from: &str, to: &str) {
    sh_git(at, &["mv", from, "between"]);
    sh_git(at, &["mv", "between", to]);
    sh_git(at, &["commit", "-qm", "rename"]);
}

#[tokio::test]
async fn two_files_a_mac_takes_for_one_are_a_conflict_there() {
    for blind in [true, false] {
        let f = fx();
        let ws = f.wt.workspace();
        // A Mac's disk takes them for one whatever git is told: both can't be there.
        if !blind && ws.join(".GIT").exists() {
            continue;
        }
        sh_git(ws, &["config", "core.ignorecase", &blind.to_string()]);
        let root = create(&f.store, json!({"title": "root"})).id;
        // Both began before either was done.
        let (first, one) = child(&f, &root).await;
        let (second, two) = child(&f, &root).await;
        commit_file(&one, "Notes.md", "one\n");
        commit_file(&two, "notes.md", "two\n");
        for id in [&first, &second] {
            set_intent(&f.store, id, TaskIntent::Done);
        }
        let left = f.wt.integrate(&root).await.unwrap();
        if !blind {
            assert!(left.is_empty(), "{left:?}");
            continue;
        }
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].conflicts, ["notes.md"]);
        assert_eq!(left[0].detail, format!("{ONE_NAME}notes.md and Notes.md"));
        // Another name, and it goes in.
        rename(&two, "notes.md", "log.md");
        assert!(f.wt.integrate(&root).await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_name_whose_case_was_changed_is_no_conflict() {
    let f = fx();
    let ws = f.wt.workspace();
    commit_file(ws, "Guide.md", "text\n");
    sh_git(ws, &["config", "core.ignorecase", "true"]);
    let root = create(&f.store, json!({"title": "root"})).id;
    let (id, at) = child(&f, &root).await;
    rename(&at, "Guide.md", "guide.md");
    set_intent(&f.store, &id, TaskIntent::Done);
    assert_eq!(f.wt.integrate(&root).await.unwrap(), []);
}
