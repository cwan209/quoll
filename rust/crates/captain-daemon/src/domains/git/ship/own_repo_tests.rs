//! A subtask in another repository than its tree: its branch is cut there and lands there, and
//! nothing merges it into the task above it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use captain_core::Task;
use serde_json::json;

use super::landing::tests::Setup;
use crate::testkit::{commit_file, create, init_repo, sh_git, waits_for};

struct Two {
    s: Setup,
    other: PathBuf,
    root: Task,
    flag: Task,
}

/// A tree in the workspace's repository with one subtask in `other`.
async fn two() -> Two {
    let s = Setup::new();
    let other = s.ws.parent().unwrap().join("other");
    init_repo(&other);
    let root = create(&s.st, json!({"title": "Checkout"}));
    let flag = create(
        &s.st,
        json!({"title": "Flag", "parentId": root.id, "repo": other.display().to_string()}),
    );
    s.wt.ensure(&root.id).await.unwrap();
    let w = s.wt.ensure(&flag.id).await.unwrap();
    assert_eq!(
        s.wt.repo_for(Some(&flag.id)).await.unwrap(),
        other.display().to_string()
    );
    commit_file(Path::new(&w.path), "flag.txt", "on\n");
    Two {
        s,
        other,
        root,
        flag,
    }
}

fn local_origin(s: &Setup, repo: &Path) {
    let origin = s.home.join("origin.git");
    let url = origin.to_str().unwrap();
    sh_git(repo, &["clone", "-q", "--bare", ".", url]);
    sh_git(repo, &["remote", "add", "origin", url]);
}

fn holds(repo: &Path, branch: &str, file: &str) -> bool {
    let files = sh_git(repo, &["ls-tree", "--name-only", branch]);
    files.lines().any(|f| f == file)
}

#[tokio::test]
async fn it_lands_in_its_own_repository_and_not_in_the_tree() {
    let Two {
        s,
        other,
        root,
        flag,
    } = two().await;
    s.pass(&flag).await;
    assert!(holds(&other, "main", "flag.txt"), "{:?}", s.asks());
    // The tree has a subtask of its own beside it, whose merge must not look for the other one.
    let form = create(&s.st, json!({"title": "Form", "parentId": root.id}));
    let w = s.wt.ensure(&form.id).await.unwrap();
    assert_eq!(
        s.wt.repo_for(Some(&form.id)).await.unwrap(),
        s.ws.display().to_string()
    );
    commit_file(Path::new(&w.path), "form.txt", "x\n");
    s.passed(&form);
    s.wt.integrate(&root.id).await.unwrap();
    assert!(s.wt.left_out(&root.id).await.unwrap().is_empty());
    s.pass(&root).await;
    assert!(holds(&s.ws, "main", "form.txt"), "{:?}", s.asks());
    assert!(!holds(&s.ws, "main", "flag.txt"));
    assert!(!holds(&other, "main", "form.txt"));
    assert_eq!(s.asks(), Vec::<String>::new());
}

/// Its repository has an origin on this disk: pushed there, and landed as well.
#[tokio::test]
async fn with_an_origin_that_has_no_prs_it_lands_too() {
    let Two { s, other, flag, .. } = two().await;
    local_origin(&s, &other);
    s.pass(&flag).await;
    assert!(holds(&other, "main", "flag.txt"), "{:?}", s.asks());
}

/// What else landed in its repository meanwhile is merged in first, as for a whole tree.
#[tokio::test]
async fn it_catches_up_with_its_own_default_branch() {
    let Two { s, other, flag, .. } = two().await;
    commit_file(&other, "theirs.txt", "y\n");
    s.pass(&flag).await;
    for file in ["flag.txt", "theirs.txt"] {
        assert!(holds(&other, "main", file), "{file}: {:?}", s.asks());
    }
}

#[tokio::test]
async fn a_task_under_it_works_where_it_does() {
    let Two { s, other, flag, .. } = two().await;
    let part = create(&s.st, json!({"title": "Docs", "parentId": flag.id}));
    let w = s.wt.ensure(&part.id).await.unwrap();
    assert_eq!(
        s.wt.repo_for(Some(&part.id)).await.unwrap(),
        other.display().to_string()
    );
    commit_file(Path::new(&w.path), "docs.txt", "z\n");
    s.passed(&part);
    s.wt.integrate(&flag.id).await.unwrap();
    s.pass(&flag).await;
    assert!(holds(&other, "main", "docs.txt"), "{:?}", s.asks());
}

/// One that starts after the other sees its work only when both are in the same repository.
#[tokio::test]
async fn one_that_waited_for_it_starts_from_its_own_repository() {
    let Two { s, root, flag, .. } = two().await;
    s.pass(&flag).await;
    let form = create(&s.st, json!({"title": "Form", "parentId": root.id}));
    waits_for(&s.st, &form.id, &flag.id);
    let w = s.wt.ensure(&form.id).await.unwrap();
    assert_eq!(
        s.wt.repo_for(Some(&form.id)).await.unwrap(),
        s.ws.display().to_string()
    );
    assert!(!Path::new(&w.path).join("flag.txt").exists());
}

#[tokio::test]
async fn a_delete_finds_each_branch_in_its_own_repository() {
    let Two {
        s,
        other,
        root,
        flag,
    } = two().await;
    let state = s.wt.inspect(&root.id).await.unwrap();
    let branch = s.wt.branch_of(&flag.id);
    assert_eq!(state.unmerged, [branch.as_str()]);
    assert_eq!(
        state.target(&branch),
        format!("{}::{branch}", other.display())
    );
    let own = s.wt.branch_of(&root.id);
    assert_eq!(state.target(&own), format!("{}::{own}", s.ws.display()));
}

/// It waited for a part of another subtask there, which is not done itself: its work would have
/// come along unchecked, and the card said that the default branch had been rewritten.
#[tokio::test]
async fn one_built_on_an_unfinished_one_lands_after_it() {
    lands_after(false).await;
}

#[tokio::test]
async fn it_lands_after_it_with_an_origin_that_has_no_prs_too() {
    lands_after(true).await;
}

async fn lands_after(origin: bool) {
    let s = Setup::new();
    let other = s.ws.parent().unwrap().join("other");
    init_repo(&other);
    if origin {
        local_origin(&s, &other);
    }
    let repo = other.display().to_string();
    let root = create(&s.st, json!({"title": "Checkout"}));
    let under =
        |title: &str, parent: &Task| create(&s.st, json!({"title": title, "parentId": parent.id}));
    let api = create(
        &s.st,
        json!({"title": "Api", "parentId": root.id, "repo": repo}),
    );
    let part = under("Part", &api);
    let w = s.wt.ensure(&part.id).await.unwrap();
    commit_file(Path::new(&w.path), "part.txt", "x\n");
    s.passed(&part);
    s.wt.integrate(&api.id).await.unwrap();
    let lib = json!({"title": "Lib", "parentId": root.id, "repo": repo});
    let lib = create(&s.st, lib);
    let w = s.wt.ensure(&lib.id).await.unwrap();
    commit_file(Path::new(&w.path), "lib.txt", "x\n");
    s.pass(&lib).await;
    let flag = json!({"title": "Flag", "parentId": root.id, "repo": repo});
    let flag = create(&s.st, flag);
    waits_for(&s.st, &flag.id, &part.id);
    waits_for(&s.st, &flag.id, &lib.id);
    let w = s.wt.ensure(&flag.id).await.unwrap();
    commit_file(Path::new(&w.path), "flag.txt", "on\n");
    s.pass(&flag).await;
    assert!(!holds(&other, "main", "part.txt"));
    assert_eq!(s.asks(), Vec::<String>::new());
    let soon = || Instant::now() + Duration::from_secs(60);
    s.ship.send_waiting(soon());
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!holds(&other, "main", "flag.txt"));

    // Both took in the library by now, so they share two last commits.
    let more = under("More", &api);
    waits_for(&s.st, &more.id, &lib.id);
    let w = s.wt.ensure(&more.id).await.unwrap();
    sh_git(Path::new(&w.path), &["merge", "-q", "--no-edit", "main"]);
    commit_file(Path::new(&w.path), "more.txt", "x\n");
    s.passed(&more);
    s.wt.integrate(&api.id).await.unwrap();
    let (a, b) = (s.wt.branch_of(&api.id), s.wt.branch_of(&flag.id));
    let shared = sh_git(&other, &["merge-base", "--all", &a, &b]);
    assert_eq!(shared.lines().count(), 2, "{shared}");
    s.pass(&api).await;
    assert!(holds(&other, "main", "part.txt"), "{:?}", s.asks());
    // Ten seconds were too few on a busy Mac.
    let end = Instant::now() + Duration::from_secs(120);
    while !holds(&other, "main", "flag.txt") && Instant::now() < end {
        s.ship.send_waiting(soon());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(holds(&other, "main", "flag.txt"), "{:?}", s.asks());
    assert_eq!(s.asks(), Vec::<String>::new());
}

/// "Flag" waits for a part of "Api", and another part of "Api" waits for "Flag".
#[tokio::test]
async fn a_part_that_came_back_with_another_ones_work_is_still_its_own() {
    let s = Setup::new();
    let other = s.ws.parent().unwrap().join("other");
    init_repo(&other);
    let repo = other.display().to_string();
    let root = create(&s.st, json!({"title": "Checkout"}));
    let api = json!({"title": "Api", "parentId": root.id, "repo": repo});
    let api = create(&s.st, api);
    let flag = json!({"title": "Flag", "parentId": root.id, "repo": repo});
    let flag = create(&s.st, flag);
    let part = create(&s.st, json!({"title": "Part", "parentId": api.id}));
    let last = create(&s.st, json!({"title": "Last", "parentId": api.id}));
    waits_for(&s.st, &flag.id, &part.id);
    waits_for(&s.st, &last.id, &flag.id);
    let work = async |t: &Task, file: &str| {
        let w = s.wt.ensure(&t.id).await.unwrap();
        commit_file(Path::new(&w.path), file, "x\n");
        PathBuf::from(w.path)
    };
    work(&part, "part.txt").await;
    s.passed(&part);
    s.wt.integrate(&api.id).await.unwrap();
    let at = work(&flag, "flag.txt").await;
    let theirs = s.wt.branch_of(&flag.id);
    let own = s.wt.ensure(&last.id).await.unwrap();
    sh_git(Path::new(&own.path), &["merge", "-q", "--no-edit", &theirs]);
    // The other one went on after that.
    commit_file(&at, "flag2.txt", "x\n");
    sh_git(Path::new(&own.path), &["merge", "-q", "--no-edit", &theirs]);
    work(&last, "last.txt").await;
    s.passed(&last);
    s.wt.integrate(&api.id).await.unwrap();
    let own = s.wt.own_work_of(&api.id).await.unwrap().unwrap();
    let tip = s.wt.branch_of(&api.id);
    let files = sh_git(&other, &["diff", "--name-only", &own.base, &tip]);
    let files: Vec<&str> = files.lines().collect();
    assert_eq!(files, ["last.txt", "part.txt"]);
}
