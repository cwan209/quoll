use super::headings;
use crate::store::model::{Data, Dep, Node};

/// Subtasks in the order of `ids`, and who waits for whom: `b<a` is b after a.
fn said(ids: &str, waits: &str) -> Vec<String> {
    let node = |id: &str| Node {
        id: id.into(),
        ..Node::default()
    };
    let d = Data {
        nodes: ids.split(' ').map(node).collect(),
        deps: (waits.split_whitespace())
            .filter_map(|w| w.split_once('<'))
            .map(|(then, first)| Dep {
                blocker_id: first.into(),
                blocked_id: then.into(),
                ..Dep::default()
            })
            .collect(),
        ..Data::default()
    };
    let kids: Vec<&Node> = d.nodes.iter().collect();
    let over = headings(&d, &kids);
    (kids.iter())
        .filter_map(|n| Some(format!("{}: {}", n.id, over.get(n.id.as_str())?.label())))
        .collect()
}

#[test]
fn a_ground_and_what_stands_on_it_are_two_steps() {
    let two = ["a: 第 1 步", "b: 第 2 步 · 同时做"];
    assert_eq!(said("a b c d", "b<a c<a d<a"), two);
    // One that waits for something outside this task too.
    assert_eq!(said("a b c d", "b<a c<a d<a d<x"), two);
}

#[test]
fn a_task_for_which_all_the_others_are_needed_is_a_step_of_its_own() {
    let three = ["a: 第 1 步", "b: 第 2 步 · 同时做", "d: 第 3 步"];
    assert_eq!(said("a b c d", "b<a c<a d<b d<c"), three);
    assert_eq!(said("a b c d", "b<a c<a d<a d<b d<c"), three);
    assert_eq!(
        said("a b c", "c<a c<b"),
        ["a: 第 1 步 · 同时做", "c: 第 2 步"]
    );
}

#[test]
fn a_task_added_later_that_waits_for_nothing_stands_apart() {
    let apart = ["a: 第 1 步", "b: 第 2 步 · 同时做", "r: 其他"];
    assert_eq!(said("a b c r s", "b<a c<a"), apart);
}

#[test]
fn an_order_that_is_not_steps_gets_no_headings() {
    for (ids, waits) in [
        ("a b c", ""),
        // One after the other: every row would get one.
        ("a b c", "b<a c<b"),
        ("a b", "b<a"),
        // c could start at once, d waits for one of two, a row stands before what it waits for.
        ("a c b d", "b<a d<a"),
        ("a b c d", "b<a c<a d<b"),
        ("b c a", "b<a c<a"),
        ("a b c d", "b<a c<a b<d"),
        // A loop in bad data.
        ("a b c", "a<b b<a c<a"),
        ("a b c", "b<a c<a b<b"),
    ] {
        assert!(said(ids, waits).is_empty(), "{ids} / {waits}");
    }
}
