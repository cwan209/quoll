use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::testkit::{Harness, commit_file, create, sh_git};

struct World {
    h: Harness,
    task: String,
    /// The task's own worktree.
    own: PathBuf,
}

/// A task with one file committed, one changed and one new.
async fn world() -> World {
    let h = Harness::new(true).await;
    let task = create(&h.store, json!({"title": "a"})).id;
    let w = h.domains.worktrees.ensure(&task).await.unwrap();
    let own = PathBuf::from(w.path);
    commit_file(&own, "done.go", "package a\n");
    fs::write(own.join("README.md"), "hello\nmore\n").unwrap();
    fs::write(own.join("new.go"), "package b\n").unwrap();
    World { h, task, own }
}

impl World {
    async fn copy(&self) -> Value {
        self.h.ok("code.copy", json!({"taskId": self.task})).await
    }

    async fn path(&self) -> PathBuf {
        let c = self.copy().await;
        assert_eq!(c["kind"], "copy", "{c}");
        c["path"].as_str().unwrap().into()
    }

    async fn clear(&self, days: u64) -> usize {
        let later = SystemTime::now() + Duration::from_secs(days * 24 * 3600);
        self.h.domains.worktrees.clear_copies(later).await
    }
}

fn status(dir: &Path) -> Vec<String> {
    let out = sh_git(dir, &["status", "--porcelain", "-uall"]);
    let mut all: Vec<String> = out.lines().map(|l| l.trim().to_owned()).collect();
    all.sort();
    all
}

#[tokio::test]
async fn the_whole_change_is_uncommitted_in_the_copy_and_nothing_else_moves() {
    let w = world().await;
    let (head, before) = (sh_git(&w.own, &["rev-parse", "HEAD"]), status(&w.own));
    let out = w.copy().await;
    assert_eq!(
        (&out["files"], &out["pending"], &out["edited"]),
        (&json!(3), &json!(0), &Value::Null),
        "{out}"
    );
    let copy = Path::new(out["path"].as_str().unwrap());
    // Committed by the agent or not, all of it: a new file as added, so an editor marks it too.
    assert_eq!(status(copy), ["A done.go", "A new.go", "M README.md"]);
    assert_eq!(sh_git(copy, &["diff", "--cached", "--name-only"]), "");
    let text = fs::read_to_string(copy.join("README.md")).unwrap();
    assert_eq!(text, "hello\nmore\n");
    assert_eq!(sh_git(copy, &["branch", "--show-current"]), "");
    assert_eq!(sh_git(&w.own, &["rev-parse", "HEAD"]), head);
    assert_eq!(status(&w.own), before);
}

#[tokio::test]
async fn opened_again_the_copy_follows_the_task_in_place() {
    let w = world().await;
    let copy = w.path().await;
    // What GoLand does with a folder it opens.
    fs::create_dir(copy.join(".idea")).unwrap();
    fs::write(copy.join(".idea/workspace.xml"), "<x/>").unwrap();
    fs::write(w.own.join("README.md"), "hello\nother\n").unwrap();
    fs::remove_file(w.own.join("new.go")).unwrap();
    commit_file(&w.own, "later.go", "package c\n");
    assert_eq!(w.path().await, copy);
    let text = fs::read_to_string(copy.join("README.md")).unwrap();
    assert_eq!(text, "hello\nother\n");
    assert!(!copy.join("new.go").exists() && copy.join(".idea/workspace.xml").exists());
    assert_eq!(
        status(&copy),
        [
            "?? .idea/workspace.xml",
            "A done.go",
            "A later.go",
            "M README.md"
        ]
    );
}

#[tokio::test]
async fn what_the_person_edited_stays_and_a_new_copy_shows_the_change() {
    let w = world().await;
    let copy = w.path().await;
    fs::write(copy.join("done.go"), "package mine\n").unwrap();
    // The same change: the copy with the edits is the one to go on in.
    assert_eq!(w.path().await, copy);
    fs::write(w.own.join("README.md"), "other\n").unwrap();
    let second = w.copy().await;
    assert_eq!(second["edited"], copy.to_str().unwrap());
    let new = PathBuf::from(second["path"].as_str().unwrap());
    assert_ne!(new, copy);
    let mine = fs::read_to_string(copy.join("done.go")).unwrap();
    assert_eq!(mine, "package mine\n");
    let theirs = fs::read_to_string(new.join("done.go")).unwrap();
    assert_eq!(theirs, "package a\n");
    // Committed in a copy: that is the person's as well.
    commit_file(&new, "note.go", "package n\n");
    fs::write(w.own.join("README.md"), "third\n").unwrap();
    let third = w.path().await;
    assert!(third != new && third != copy);
    assert_eq!(w.clear(30).await, 1);
    assert!(copy.exists() && new.exists() && !third.exists());
}

#[tokio::test]
async fn a_copy_goes_a_week_after_it_was_opened_last() {
    let w = world().await;
    let copy = w.path().await;
    assert_eq!(w.clear(6).await, 0);
    // Kept while a file that git ignores is in it: nobody can say whose it is.
    let repo = w.h.ok("code.dir", json!({})).await["path"].clone();
    let exclude = Path::new(repo.as_str().unwrap()).join(".git/info/exclude");
    fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    fs::write(exclude, ".env\n").unwrap();
    fs::write(copy.join(".env"), "KEY=1\n").unwrap();
    assert_eq!(w.clear(8).await, 0);
    fs::remove_file(copy.join(".env")).unwrap();
    assert_eq!(w.clear(8).await, 1);
    assert!(!copy.exists() && w.own.join("new.go").exists());
    let listed = sh_git(&w.own, &["worktree", "list"]);
    assert_eq!(listed.lines().count(), 2, "{listed}");
    assert_eq!(w.path().await, copy);
}

#[tokio::test]
async fn a_finished_tasks_copy_comes_from_its_branch() {
    let w = world().await;
    commit_file(&w.own, "new.go", "package b\n");
    w.h.domains.worktrees.remove(&w.own, true).await.unwrap();
    let copy = w.path().await;
    assert_eq!(status(&copy), ["A done.go", "A new.go", "M README.md"]);
}

#[tokio::test]
async fn without_a_change_or_a_repository_the_tasks_folder_opens() {
    let h = Harness::new(true).await;
    let task = create(&h.store, json!({"title": "a"})).id;
    let asked = json!({"taskId": task});
    let out = h.ok("code.copy", asked.clone()).await;
    assert_eq!(out["kind"], "repo");
    assert!(out["note"].as_str().unwrap().contains("not run yet"));
    let w = h.domains.worktrees.ensure(&task).await.unwrap();
    let out = h.ok("code.copy", asked).await;
    assert_eq!(
        (&out["kind"], &out["path"]),
        (&json!("worktree"), &json!(w.path))
    );
}

/// The filter turns what is on disk into something else, as git-lfs does with a large file.
#[tokio::test]
async fn a_large_file_is_itself_in_the_copy_not_its_pointer() {
    let w = world().await;
    sh_git(&w.own, &["config", "filter.up.clean", "tr a-z A-Z"]);
    sh_git(&w.own, &["config", "filter.up.smudge", "tr A-Z a-z"]);
    commit_file(&w.own, ".gitattributes", "*.up filter=up\n");
    commit_file(&w.own, "done.up", "one\n");
    fs::write(w.own.join("staged.up"), "two\n").unwrap();
    sh_git(&w.own, &["add", "-A"]);
    fs::write(w.own.join("new.up"), "three\n").unwrap();
    let copy = w.path().await;
    let read = |n: &str| fs::read_to_string(copy.join(n)).unwrap();
    let all = ["done.up", "staged.up", "new.up"].map(read);
    assert_eq!(all, ["one\n", "two\n", "three\n"]);
    // Opened again: nothing in it counts as the person's.
    fs::write(w.own.join("new.up"), "four\n").unwrap();
    assert_eq!(w.path().await, copy);
    assert_eq!(read("new.up") + &read("done.up"), "four\none\n");
    // Changed and put back.
    fs::write(w.own.join("done.up"), "other\n").unwrap();
    assert_eq!(w.path().await, copy);
    assert_eq!(read("done.up"), "other\n");
    sh_git(&w.own, &["checkout", "done.up"]);
    assert_eq!(w.path().await, copy);
    assert_eq!(read("done.up"), "one\n");
    // Finished: from its branch, in the same copy.
    commit_file(&w.own, "new.up", "five\n");
    w.h.domains.worktrees.remove(&w.own, true).await.unwrap();
    assert_eq!(w.path().await, copy);
    assert_eq!(read("new.up") + &read("done.up"), "five\none\n");
    assert_eq!(w.clear(8).await, 1);
}
