//! Which commit a task's changes are shown from when main went on (Luke 12/30: a PR with one document
//! listed 52 files, most of them others').

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::testkit::{Harness, commit_file, create, sh_git};

struct World {
    h: Harness,
    other: PathBuf,
    root: String,
    _tmp: tempfile::TempDir,
}

/// A tree whose own branch starts at an old main.
async fn world(root: Value) -> World {
    let h = Harness::new(true).await;
    let tmp = tempfile::tempdir().unwrap();
    let (hub, other) = (tmp.path().join("hub.git"), tmp.path().join("other"));
    let (hub, at) = (hub.to_str().unwrap(), other.to_str().unwrap());
    sh_git(&h.ws, &["clone", "-q", "--bare", ".", hub]);
    sh_git(&h.ws, &["remote", "add", "origin", hub]);
    sh_git(&h.ws, &["fetch", "-q", "origin"]);
    sh_git(&h.ws, &["clone", "-q", hub, at]);
    let root = create(&h.store, root).id;
    let w = World {
        h,
        other,
        root,
        _tmp: tmp,
    };
    w.h.domains.worktrees.ensure(&w.root).await.unwrap();
    w
}

impl World {
    /// Somebody's PR is merged on GitHub.
    fn main_goes_on(&self) {
        commit_file(&self.other, "theirs.go", "package a\n");
        sh_git(&self.other, &["push", "-q", "origin", "HEAD:main"]);
        sh_git(&self.h.ws, &["fetch", "-q", "origin"]);
    }

    async fn subtask(&self) -> (String, PathBuf) {
        let t = json!({"title": "doc", "parentId": self.root});
        let id = create(&self.h.store, t).id;
        let w = self.h.domains.worktrees.ensure(&id).await.unwrap();
        (id, w.path.into())
    }

    async fn files(&self, id: &str) -> Vec<String> {
        let d = self.h.ok("code.diff", json!({"taskId": id})).await;
        let f = d["files"].as_array().unwrap().iter();
        f.map(|f| f["path"].as_str().unwrap().to_owned()).collect()
    }

    /// In the worktree, committed, and in the copy for the editor.
    async fn shows_only_the_document(&self, id: &str, dir: &Path) {
        std::fs::write(dir.join("doc.md"), "# Why\n").unwrap();
        assert_eq!(self.files(id).await, ["doc.md"]);
        commit_file(dir, "doc.md", "# Why\n");
        assert_eq!(self.files(id).await, ["doc.md"]);
        let c = self.h.ok("code.copy", json!({"taskId": id})).await;
        assert_eq!((&c["files"], &c["note"]), (&json!(1), &Value::Null), "{c}");
    }
}

#[tokio::test]
async fn a_subtask_with_its_own_pr_cut_from_a_newer_main_than_its_parent() {
    let w = world(json!({"title": "root", "prPerSubtask": true})).await;
    w.main_goes_on();
    let (id, dir) = w.subtask().await;
    assert!(dir.join("theirs.go").exists(), "cut from the new main");
    w.shows_only_the_document(&id, &dir).await;
}

#[tokio::test]
async fn a_subtask_whose_agent_moved_its_branch_to_the_new_main() {
    for own_pr in [true, false] {
        let w = world(json!({"title": "root", "prPerSubtask": own_pr})).await;
        let (id, dir) = w.subtask().await;
        w.main_goes_on();
        sh_git(&dir, &["reset", "-q", "--hard", "origin/main"]);
        commit_file(&dir, "doc.md", "# What\n");
        w.shows_only_the_document(&id, &dir).await;
    }
}

#[tokio::test]
async fn a_task_of_its_own_while_the_local_main_is_behind() {
    let w = world(json!({"title": "root"})).await;
    w.main_goes_on();
    let id = create(&w.h.store, json!({"title": "alone"})).id;
    let made = w.h.domains.worktrees.ensure(&id).await.unwrap();
    w.shows_only_the_document(&id, Path::new(&made.path)).await;
}
