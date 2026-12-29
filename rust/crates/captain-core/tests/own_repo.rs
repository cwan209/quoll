#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A subtask in another repository than its tree: its own PR, and a tree moved under a task takes
//! its repository along.

use captain_core::domains::tasks::{MoveParams, TaskCreateParams, TaskPatch, UpdateParams};
use captain_core::domains::worktrees::RecordWorktreeParams;
use captain_core::{Core, Ctx, Task};

fn ctx() -> Ctx {
    Ctx::new("user", "2026-12-29T02:00:00.000Z")
}

fn params(title: &str, parent: Option<&Task>, repo: Option<&str>) -> TaskCreateParams {
    TaskCreateParams {
        title: title.into(),
        parent_id: parent.map(|t| t.id.clone()),
        repo: repo.map(str::to_owned),
        ..TaskCreateParams::default()
    }
}

fn new(core: &mut Core, title: &str, parent: Option<&Task>, repo: Option<&str>) -> Task {
    let p = params(title, parent, repo);
    core.task_create(&ctx(), &p).unwrap().result.task
}

fn branch(core: &mut Core, t: &Task, repo: &str) {
    let p = RecordWorktreeParams {
        task_id: t.id.clone(),
        repo: repo.into(),
        path: format!("/wt/{}", t.id),
        branch: format!("quoll/{}", t.id),
        base_sha: "0".repeat(40),
    };
    core.worktree_record(&ctx(), &p).unwrap();
}

fn put(core: &mut Core, t: &Task, under: Option<&Task>) -> captain_core::Result<Task> {
    let p = MoveParams {
        id: t.id.clone(),
        new_parent_id: under.map(|t| t.id.clone()),
        before: None,
        expect_version: core.task_row(&t.id).unwrap().version,
    };
    core.task_move(&ctx(), &p).map(|o| o.result.task)
}

fn patch(core: &mut Core, t: &Task, patch: TaskPatch) -> captain_core::Result<Task> {
    let p = UpdateParams {
        id: t.id.clone(),
        expect_version: core.task_row(&t.id).unwrap().version,
        patch,
    };
    core.task_update(&ctx(), &p).map(|o| o.result.task)
}

fn to_repo(repo: Option<&str>) -> TaskPatch {
    TaskPatch {
        repo: Some(repo.map(str::to_owned)),
        ..TaskPatch::default()
    }
}

#[test]
fn it_is_a_pr_of_its_own_and_the_rest_goes_out_with_the_tree() {
    let mut core = Core::open_in_memory().unwrap();
    let root = new(&mut core, "root", None, Some("app"));
    let part = new(&mut core, "part", Some(&root), Some("app/"));
    assert_eq!(part.repo, None, "the tree's own repository is no other");
    let flag = new(&mut core, "flag", Some(&part), Some("flags"));
    assert_eq!(flag.repo.as_deref(), Some("flags"));
    let step = new(&mut core, "step", Some(&flag), Some("flags"));
    assert_eq!(step.repo, None);

    assert!(core.is_pr_unit(&flag).unwrap());
    assert!(core.has_own_check(&flag, false).unwrap());
    for t in [&root, &part, &step] {
        assert!(!core.is_pr_unit(t).unwrap(), "{}", t.title);
    }
    let units: Vec<String> = (core.pr_units_of(&root.id).unwrap().into_iter())
        .map(|t| t.title)
        .collect();
    assert_eq!(units, ["flag"]);
    assert!(core.goes_out_in(&root.id).unwrap().is_empty());
    assert!(core.goes_out_in(&part.id).unwrap().is_empty());
    assert_eq!(
        core.goes_out_in(&step.id).unwrap(),
        std::slice::from_ref(&flag.id)
    );
    let brief = core.task_brief(&flag.id).unwrap().brief;
    assert!(brief.contains("its own draft PR"), "{brief}");
    let state = core.check_state().unwrap();
    assert!(state.replay.is_empty(), "{:?}", state.replay);
}

#[test]
fn what_cannot_have_another_repository_is_refused() {
    let mut core = Core::open_in_memory().unwrap();
    let plain = TaskCreateParams {
        no_repo: Some(true),
        ..params("research", None, None)
    };
    let plain = core.task_create(&ctx(), &plain).unwrap().result.task;
    let mut refused = |p: TaskCreateParams| {
        let e = core.task_create(&ctx(), &p).unwrap_err();
        e.to_string()
    };
    let e = refused(params("flag", Some(&plain), Some("flags")));
    assert!(e.contains("works in no repository"), "{e}");
    let root = new(&mut core, "root", None, Some("app"));
    let split = TaskCreateParams {
        pr_per_subtask: Some(true),
        ..params("flag", Some(&root), Some("flags"))
    };
    let e = core.task_create(&ctx(), &split).unwrap_err().to_string();
    assert!(e.contains("PR"), "{e}");
}

#[test]
fn it_is_chosen_later_only_until_there_is_a_branch() {
    let mut core = Core::open_in_memory().unwrap();
    let root = new(&mut core, "root", None, Some("app"));
    let flag = new(&mut core, "flag", Some(&root), None);
    let set = patch(&mut core, &flag, to_repo(Some("flags"))).unwrap();
    assert_eq!(set.repo.as_deref(), Some("flags"));
    let back = patch(&mut core, &flag, to_repo(Some("app"))).unwrap();
    assert_eq!(back.repo, None);
    branch(&mut core, &flag, "/ws/app");
    let e = patch(&mut core, &flag, to_repo(Some("flags"))).unwrap_err();
    assert!(e.to_string().contains("already has worktrees"), "{e}");
}

#[test]
fn a_running_tree_goes_under_a_task_of_another_repository_and_out_again() {
    let mut core = Core::open_in_memory().unwrap();
    let root = new(&mut core, "root", None, Some("app"));
    branch(&mut core, &root, "/ws/app");
    let flag = new(&mut core, "flag", None, Some("flags"));
    branch(&mut core, &flag, "/ws/flags");

    let moved = put(&mut core, &flag, Some(&root)).unwrap();
    assert_eq!(moved.repo.as_deref(), Some("flags"));
    assert!(core.is_pr_unit(&moved).unwrap());
    let out = put(&mut core, &flag, None).unwrap();
    assert_eq!(out.repo.as_deref(), Some("flags"));
    assert!(!core.is_pr_unit(&out).unwrap());

    // Under a tree of its own repository it is a subtask like any other.
    let other = new(&mut core, "other", None, Some("flags"));
    assert_eq!(put(&mut core, &flag, Some(&other)).unwrap().repo, None);

    // One cut from its tree's branch still cannot leave that repository.
    let sub = new(&mut core, "sub", Some(&root), None);
    branch(&mut core, &sub, "/ws/app");
    let e = put(&mut core, &sub, Some(&other)).unwrap_err();
    assert!(e.to_string().contains("already has worktrees"), "{e}");
}
