#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Which cancelled tasks go to the archive by themselves.

use captain_core::domains::asks::DismissParams;
use captain_core::domains::tasks::{IdParams, TaskCreateParams, TaskPatch, UpdateParams};
use captain_core::{AskKind, Core, CreateAskParams, Ctx, TaskIntent};

fn at(minute: u32) -> String {
    format!("2026-12-28T22:{minute:02}:00.000Z")
}

fn ctx(minute: u32) -> Ctx {
    Ctx::new("user", at(minute))
}

fn create(core: &mut Core, title: &str, parent: Option<&str>) -> String {
    let p = TaskCreateParams {
        title: title.into(),
        parent_id: parent.map(str::to_owned),
        ..TaskCreateParams::default()
    };
    core.task_create(&ctx(0), &p).unwrap().result.task.id
}

fn set(core: &mut Core, minute: u32, id: &str, intent: TaskIntent) {
    let p = UpdateParams {
        id: id.into(),
        expect_version: core.task_row(id).unwrap().version,
        patch: TaskPatch {
            intent: Some(intent),
            ..TaskPatch::default()
        },
    };
    core.task_update(&ctx(minute), &p).unwrap();
}

#[test]
fn only_a_main_task_cancelled_a_while_ago() {
    let mut core = Core::open_in_memory().unwrap();
    let main = create(&mut core, "main", None);
    let live = create(&mut core, "live", None);
    let part = create(&mut core, "part of a live one", Some(&live));
    let done = create(&mut core, "done", None);
    set(&mut core, 5, &main, TaskIntent::Cancelled);
    set(&mut core, 1, &part, TaskIntent::Cancelled);
    set(&mut core, 1, &done, TaskIntent::Done);
    assert!(core.cancelled_until(&at(4)).unwrap().is_empty());
    assert_eq!(
        core.cancelled_until(&at(5)).unwrap(),
        std::slice::from_ref(&main)
    );
    // Taken up again and cancelled again: the time counts anew.
    set(&mut core, 6, &main, TaskIntent::Todo);
    assert!(core.cancelled_until(&at(9)).unwrap().is_empty());
    set(&mut core, 8, &main, TaskIntent::Cancelled);
    assert!(core.cancelled_until(&at(7)).unwrap().is_empty());
    assert_eq!(core.cancelled_until(&at(8)).unwrap(), [main]);
}

#[test]
fn one_brought_back_stays_until_it_is_cancelled_again() {
    let mut core = Core::open_in_memory().unwrap();
    let id = create(&mut core, "main", None);
    set(&mut core, 1, &id, TaskIntent::Cancelled);
    let p = IdParams::new(id.clone());
    core.task_archive(&ctx(2), &p).unwrap();
    assert!(core.cancelled_until(&at(9)).unwrap().is_empty());
    core.task_unarchive(&ctx(3), &p).unwrap();
    assert!(core.cancelled_until(&at(9)).unwrap().is_empty());
    set(&mut core, 4, &id, TaskIntent::Todo);
    set(&mut core, 5, &id, TaskIntent::Cancelled);
    assert_eq!(core.cancelled_until(&at(9)).unwrap(), [id]);
}

#[test]
fn an_open_card_in_its_tree_holds_it_back() {
    let mut core = Core::open_in_memory().unwrap();
    let id = create(&mut core, "main", None);
    let part = create(&mut core, "part", Some(&id));
    set(&mut core, 1, &id, TaskIntent::Cancelled);
    let p = CreateAskParams {
        task_id: Some(part),
        body: "Keep the branch?".into(),
        kind: Some(AskKind::Question),
        route_to: Some("user".into()),
        ..CreateAskParams::default()
    };
    let ask = core.ask_create(&ctx(1), &p).unwrap().result.ask;
    assert!(core.cancelled_until(&at(9)).unwrap().is_empty());
    let p = DismissParams {
        id: ask.id,
        reason: None,
    };
    core.ask_dismiss(&ctx(2), &p).unwrap();
    assert_eq!(core.cancelled_until(&at(9)).unwrap(), [id]);
}
