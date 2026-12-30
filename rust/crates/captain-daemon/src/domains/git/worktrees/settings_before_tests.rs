use std::path::PathBuf;

use serde_json::json;

use super::super::tests::{Fx, fx};
use super::made_up;
use crate::testkit::{create, sh_git};

#[test]
fn an_address_no_person_has() {
    for e in [
        "test",
        "t@t",
        "you@example.com",
        "test@test.com",
        "a@b.test",
        "dev@build.local",
        "noreply@anthropic.com",
        "Claude@Anthropic.com",
    ] {
        assert!(made_up(e), "{e}");
    }
    for e in [
        "ada@lovelace.dev",
        "ada@test-labs.com",
        "ada@anthropic.com",
        "1+ada@users.noreply.github.com",
    ] {
        assert!(!made_up(e), "{e}");
    }
}

struct Shared {
    f: Fx,
    repo: PathBuf,
    task: String,
    worktree: PathBuf,
}

/// A repository whose `main` pulls from `origin`, set up by `person`, with one task at work.
async fn shared(person: &[&[&str]]) -> Shared {
    let f = fx();
    let repo = f.tmp.path().join("ws");
    let hub = f.tmp.path().join("hub.git");
    let hub = hub.to_string_lossy();
    sh_git(&repo, &["init", "-q", "--bare", "-b", "main", &hub]);
    sh_git(&repo, &["remote", "add", "origin", &hub]);
    sh_git(&repo, &["push", "-q", "-u", "origin", "HEAD:main"]);
    sh_git(&repo, &["remote", "set-head", "origin", "main"]);
    for args in person {
        sh_git(&repo, args);
    }
    let task = create(&f.store, json!({"title": "t"})).id;
    let worktree = f.wt.ensure(&task).await.unwrap().path.into();
    Shared {
        f,
        repo,
        task,
        worktree,
    }
}

impl Shared {
    fn local(&self) -> String {
        let all = sh_git(&self.repo, &["config", "--local", "--list"]);
        let mut all: Vec<&str> = all.lines().collect();
        all.sort_unstable();
        all.join("\n")
    }

    async fn hand_over(&self) {
        self.f.wt.settle_branch(&self.task).await.unwrap();
    }
}

#[tokio::test]
async fn a_name_that_a_test_set_does_not_stay() {
    let own: &[&str] = &["config", "user.email", "ada@lovelace.dev"];
    for person in [&[] as &[&[&str]], &[own]] {
        let s = shared(person).await;
        let before = s.local();
        sh_git(&s.worktree, &["config", "user.email", "test@example.com"]);
        sh_git(&s.worktree, &["config", "user.name", "Test"]);
        s.hand_over().await;
        assert_eq!(s.local(), before);
    }
}

#[tokio::test]
async fn one_the_person_set_stays() {
    let s = shared(&[&["config", "user.email", "me@example.com"]]).await;
    s.hand_over().await;
    assert!(s.local().contains("user.email=me@example.com"));
    sh_git(&s.repo, &["config", "user.email", "ada@lovelace.dev"]);
    s.hand_over().await;
    assert!(s.local().contains("user.email=ada@lovelace.dev"));
}

#[tokio::test]
async fn origin_comes_back_with_what_pulled_from_it() {
    let s = shared(&[]).await;
    let refs = || sh_git(&s.repo, &["for-each-ref", "refs/remotes"]);
    let before = (s.local(), refs());
    sh_git(&s.worktree, &["remote", "remove", "origin"]);
    assert_ne!((s.local(), refs()), before);
    s.hand_over().await;
    assert_eq!((s.local(), refs()), before);
}

/// `git clone -o github`.
#[tokio::test]
async fn so_does_a_remote_of_another_name() {
    let s = shared(&[&["remote", "rename", "origin", "company"]]).await;
    let refs = || sh_git(&s.repo, &["for-each-ref", "refs/remotes"]);
    let before = (s.local(), refs());
    assert!(before.1.contains("refs/remotes/company/HEAD"));
    sh_git(&s.worktree, &["remote", "remove", "company"]);
    s.hand_over().await;
    assert_eq!((s.local(), refs()), before);
}

#[tokio::test]
async fn a_task_that_is_thrown_away_leaves_nothing_either() {
    let s = shared(&[]).await;
    let before = s.local();
    sh_git(&s.worktree, &["config", "user.email", "test@example.com"]);
    sh_git(&s.worktree, &["remote", "remove", "origin"]);
    s.f.wt.remove(&s.worktree, true).await.unwrap();
    assert_eq!(s.local(), before);
}

#[tokio::test]
async fn a_renamed_origin_and_one_removed_without_any_task_are_the_persons() {
    let s = shared(&[]).await;
    sh_git(&s.repo, &["remote", "rename", "origin", "upstream"]);
    s.hand_over().await;
    assert_eq!(sh_git(&s.repo, &["remote"]).trim(), "upstream");

    let s = shared(&[]).await;
    s.f.wt.remove(&s.worktree, true).await.unwrap();
    sh_git(&s.repo, &["remote", "remove", "origin"]);
    let next = create(&s.f.store, json!({"title": "next"})).id;
    s.f.wt.ensure(&next).await.unwrap();
    assert_eq!(sh_git(&s.repo, &["remote"]).trim(), "");
}
