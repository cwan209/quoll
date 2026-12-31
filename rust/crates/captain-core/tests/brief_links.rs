#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The pages the main task is based on reach the agent of every subtask.

use captain_core::domains::tasks::TaskCreateParams;
use captain_core::{Core, Ctx, Task};

fn new(core: &mut Core, title: &str, parent: Option<&Task>, brief: &str) -> Task {
    let p = TaskCreateParams {
        title: title.into(),
        parent_id: parent.map(|t| t.id.clone()),
        brief: Some(brief.into()),
        ..TaskCreateParams::default()
    };
    let ctx = Ctx::new("user", "2026-12-31T02:00:00.000Z");
    core.task_create(&ctx, &p).unwrap().result.task
}

#[test]
fn a_subtask_is_told_the_pages_nothing_else_in_its_brief_names() {
    let mut core = Core::open_in_memory().unwrap();
    let ticket = "https://acme.atlassian.net/browse/ABC-1";
    let design = "https://acme.atlassian.net/wiki/x/1";
    let brief = format!("Stay signed in. [ABC-1 Logged out]({ticket}), {design}");
    let root = new(&mut core, "root", None, &brief);
    let part = new(&mut core, "part", Some(&root), "The page.");
    let leaf = new(&mut core, "leaf", Some(&part), &format!("As in {design}."));
    let said = |t: &Task| core.task_brief(&t.id).unwrap().brief;

    let heading = "Pages the whole task is based on:";
    assert!(!said(&root).contains(heading));
    // The parent's brief is quoted there as it is.
    assert!(!said(&part).contains(heading));
    let leaf = said(&leaf);
    let more = leaf.split_once(heading).unwrap().1;
    assert!(
        more.contains(&format!("- ABC-1 Logged out: {ticket}")),
        "{leaf}"
    );
    assert!(!more.contains(design), "{leaf}");
}
