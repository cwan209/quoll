use std::collections::HashSet;

use crate::store::model::{Ask, Run};

use super::*;
use crate::ui::tone::Tone;

fn node(id: &str, state: &str, kids: u32) -> Node {
    Node {
        id: id.into(),
        display_state: state.into(),
        child_count: kids,
        current_run_id: Some(format!("r_{id}")),
        ..Node::default()
    }
}

fn run(id: &str, task: &str, role: &str, state: &str) -> (String, Run) {
    let r = Run {
        id: id.into(),
        task_id: Some(task.into()),
        role: role.into(),
        state: state.into(),
        ..Run::default()
    };
    (id.into(), r)
}

#[test]
fn a_check_after_a_task_was_done_does_not_take_the_done_back() {
    let done = node("x", "done", 0);
    let mut d = Data {
        nodes: vec![done.clone()],
        ..Data::default()
    };
    d.runs.extend([run("r_v", "x", "verifier", "working")]);
    assert_eq!(Status::of(&d, &done), Status::Done);
    // Its row stays as quiet as before, and its page says what goes on.
    let head = crate::views::result::model::headline(&d, &done);
    assert_eq!(head.text, "做完了，正在补一次验收");
    assert_eq!(head.tone, Tone::Success);
    // Sent back for what the check found, it is not done.
    let back = node("x", "verify", 0);
    assert_eq!(Status::of(&d, &back), Status::Verifying);
}

/// Every page said "Not started" for as long as the install took (exploratory HS246).
#[test]
fn a_task_whose_folder_is_got_ready_is_not_called_not_started() {
    use crate::store::model::CheckNow;
    use crate::views::sidebar::rollup::Rollup;
    use crate::views::standing::standing;
    let mut part = node("part", "ready", 0);
    part.parent_id = Some("top".into());
    let mut d = Data {
        nodes: vec![node("top", "todo", 1), part],
        ..Data::default()
    };
    let says = |d: &Data, id: &str| {
        let n = d.node(id).unwrap();
        let status = Rollup::new(d).status(d, n);
        (status, standing(d, n, status, None, None).unwrap())
    };
    assert_eq!(says(&d, "part").0, Status::Todo);
    let now = CheckNow {
        minutes: 2,
        at: Some(("npm ci".into(), 0)),
    };
    d.setting_up.insert("part".into(), now);
    assert_eq!(
        says(&d, "part"),
        (Status::Preparing, "正在准备 · 2 分钟".into())
    );
    assert_eq!(says(&d, "top").0, Status::Running);
    // Both at once: a parent is set up beside its subtask.
    let own = d.setting_up["part"].clone();
    d.setting_up.insert("top".into(), own);
    assert_eq!(says(&d, "top").0, Status::Running);
    d.setting_up.remove("part");
    assert_eq!(says(&d, "top").0, Status::Preparing);
    d.nodes[1].display_state = "running".into();
    assert_eq!(says(&d, "top").0, Status::Running);
    // An agent that works beside it, as after a new install, says more.
    d.nodes[1].display_state = "running".into();
    d.runs.extend([run("r_part", "part", "worker", "working")]);
    assert_eq!(says(&d, "part").0, Status::Running);
}

#[test]
fn asks_win_then_options_then_verifiers_then_idle_leaves() {
    let leaf = node("leaf", "running", 0);
    let parent = node("parent", "running", 2);
    let mut d = Data {
        nodes: vec![leaf.clone(), parent.clone()],
        ..Data::default()
    };
    assert_eq!(Status::of(&d, &leaf), Status::Running);
    d.runs.extend([
        run("r_leaf", "leaf", "worker", "idle"),
        run("r_parent", "parent", "leader", "idle"),
    ]);
    assert_eq!(Status::of(&d, &leaf), Status::Idle);
    // A finished turn waits on the tree, not on the person: only an ask says "needs you".
    assert_eq!(Status::Idle.label(), "没人在做");
    // A parent's leader idles while its children work: still running.
    assert_eq!(Status::of(&d, &parent), Status::Running);
    d.runs.extend([run("r_v", "leaf", "verifier", "working")]);
    assert_eq!(Status::of(&d, &leaf), Status::Verifying);
    // A verifier that has ended no longer counts.
    if let Some(v) = d.runs.get_mut("r_v") {
        v.state = "exited".into();
    }
    assert_eq!(Status::of(&d, &leaf), Status::Idle);
    let (id, mut check) = run("r_p", "leaf", "verifier", "working");
    check.purpose = Some("plan_check".into());
    d.runs.insert(id, check);
    assert_eq!(Status::of(&d, &leaf), Status::PlanCheck);
    let mut option = node("o", "todo", 0);
    option.is_option = true;
    assert_eq!(Status::of(&d, &option), Status::Option);
    d.loose_asks.push(Ask {
        task_id: Some("leaf".into()),
        ..Ask::default()
    });
    assert_eq!(Status::of(&d, &leaf), Status::NeedsYou);
    assert_eq!(Status::of(&d, &node("x", "draft", 0)), Status::Draft);
    assert_eq!(Status::of(&d, &node("x", "ready", 0)), Status::Todo);
    // #670: marked blocked (a pause) reads apart from waiting on a blocker.
    let mut paused = node("p", "blocked", 2);
    assert_eq!(Status::of(&d, &paused), Status::Blocked);
    paused.intent = "blocked".into();
    assert_eq!(Status::of(&d, &paused), Status::Paused);
}

#[test]
fn a_task_whose_check_commands_run_is_being_checked() {
    let mut leaf = node("leaf", "running", 0);
    leaf.intent = "verify".into();
    let mut d = Data {
        nodes: vec![leaf.clone()],
        ..Data::default()
    };
    d.runs.extend([run("r_leaf", "leaf", "worker", "idle")]);
    assert_eq!(Status::of(&d, &leaf), Status::Verifying);
    leaf.intent = "todo".into();
    assert_eq!(Status::of(&d, &leaf), Status::Idle);
}

#[test]
fn a_parent_is_idle_once_nothing_below_it_works() {
    let top = node("top", "running", 1);
    let mut kid = node("kid", "running", 0);
    kid.parent_id = Some("top".into());
    let mut d = Data {
        nodes: vec![top.clone(), kid],
        ..Data::default()
    };
    d.runs.extend([
        run("r_top", "top", "leader", "idle"),
        run("r_kid", "kid", "worker", "working"),
    ]);
    assert_eq!(Status::of(&d, &top), Status::Running);
    // Its leader stopped, its subtask still at work: not "to do".
    assert_eq!(Status::of(&d, &node("top", "todo", 1)), Status::Running);
    if let Some(r) = d.runs.get_mut("r_kid") {
        r.state = "idle".into();
    }
    assert_eq!(Status::of(&d, &top), Status::Idle);
    // The leader's own turn counts too.
    if let Some(r) = d.runs.get_mut("r_top") {
        r.agent_status = Some("working".into());
    }
    assert_eq!(Status::of(&d, &top), Status::Running);
}

#[test]
fn an_agent_at_work_never_reads_idle_or_draft() {
    let draft = node("d", "draft", 0);
    let leaf = node("leaf", "running", 0);
    let mut d = Data {
        nodes: vec![draft.clone(), leaf.clone()],
        ..Data::default()
    };
    d.runs.extend([
        run("r_d", "d", "leader", "idle"),
        run("r_leaf", "leaf", "worker", "idle"),
    ]);
    assert_eq!(Status::of(&d, &draft), Status::Draft);
    assert_eq!(Status::of(&d, &leaf), Status::Idle);
    for r in d.runs.values_mut() {
        r.agent_status = Some("working".into());
    }
    assert_eq!(Status::of(&d, &draft), Status::Planning);
    assert_eq!(Status::of(&d, &leaf), Status::Running);
    if let Some(r) = d.runs.get_mut("r_d") {
        (r.state, r.agent_status) = ("working".into(), None);
    }
    assert_eq!(Status::of(&d, &draft), Status::Planning);
    // It handed the plan in and stopped.
    if let Some(r) = d.runs.get_mut("r_d") {
        r.agent_status = Some("done".into());
    }
    assert_eq!(Status::of(&d, &draft), Status::Draft);
}

#[test]
fn each_colour_means_one_thing() {
    use Status::*;
    let all = [
        NeedsYou, Running, Idle, Verifying, PlanCheck, Planning, Failed, Blocked, Paused, Draft,
        Todo, Done, Cancelled, Option, Archived,
    ];
    for s in all {
        let want = match s {
            NeedsYou => Tone::Waiting,
            Done => Tone::Success,
            Failed => Tone::Failed,
            Running | Verifying | PlanCheck | Planning => Tone::Running,
            _ => Tone::Text,
        };
        assert_eq!(s.tone(), want, "{s:?}");
    }
    // Two states of different colours never share a shape, so none relies on colour alone.
    for (a, b) in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
        assert!(
            a.shape() != b.shape() || a.tone() == b.tone(),
            "{a:?} {b:?}"
        );
    }
    let labels: HashSet<_> = all.iter().map(|s| s.label()).collect();
    assert_eq!(labels.len(), all.len());
}

/// The daemon's "todo" and "draft" stand for more than their words (12/24).
#[test]
fn not_started_is_said_only_of_what_nobody_touched_and_nothing_holds() {
    let mut d = Data {
        nodes: vec![
            node("first", "ready", 0),
            node("then", "todo", 0),
            node("above", "todo", 1),
            node("below", "todo", 0),
            node("plan", "draft", 0),
        ],
        ..Data::default()
    };
    d.nodes[3].parent_id = Some("above".into());
    let of = |d: &Data, i: usize| Status::of(d, &d.nodes[i]);
    assert_eq!(of(&d, 0), Status::Todo);
    assert_eq!(of(&d, 1), Status::Todo);
    d.deps
        .push(crate::views::task::fixtures::dep("first", "then"));
    assert_eq!(of(&d, 1), Status::Blocked, "waits for the first");
    d.nodes[2].intent = "blocked".into();
    assert_eq!(of(&d, 3), Status::Blocked, "what is above it is paused");
    let (id, mut stopped) = run("r", "first", "worker", "killed");
    d.runs.insert(id.clone(), stopped.clone());
    assert_eq!(of(&d, 0), Status::Idle, "stopped halfway");
    stopped.variant = Some(1);
    d.runs.insert(id, stopped);
    assert_eq!(of(&d, 0), Status::Todo, "an eval's version is not its work");
    d.nodes[4].intent = "cancelled".into();
    assert_eq!(of(&d, 4), Status::Cancelled);
    d.nodes[4].intent = "done".into();
    assert_eq!(of(&d, 4), Status::Done);
}

/// Its subtasks stayed "Not running" and "Not started" under a cancelled part, as if somebody had to
/// go on with them.
#[test]
fn what_is_left_in_a_cancelled_part_is_cancelled_with_it() {
    use crate::views::task::fixtures::{get, tree, with_run};
    let mut d = tree();
    for n in &mut d.nodes {
        match n.id.as_str() {
            "t_2" => (n.intent, n.display_state) = ("cancelled".into(), "cancelled".into()),
            "t_4" => n.display_state = "blocked".into(),
            _ => {}
        }
    }
    let status = |d: &Data| Status::of(d, get(d, "t_4"));
    assert_eq!(status(&d), Status::Cancelled);
    assert_eq!(Status::of(&d, get(&d, "t_3")), Status::Todo);
    let set = |d: &mut Data, state: &str| {
        for n in d.nodes.iter_mut().filter(|n| n.id == "t_4") {
            n.display_state = state.into();
        }
    };
    set(&mut d, "done");
    assert_eq!(status(&d), Status::Done, "what is done stays done");
    // The person set an agent on it all the same.
    with_run(&mut d, "t_4", "r_1", "opus");
    set(&mut d, "running");
    assert_eq!(status(&d), Status::Running);
}

/// Three agents were at it, and the sidebar, the plan and its page said "Not started" (exploratory
/// HS284, 12/30).
#[test]
fn a_task_with_an_eval_going_on_is_in_work() {
    use crate::views::sidebar::rollup::Rollup;
    use crate::views::standing::{standing, word};

    let mut try_1 = run("r_1", "x", "worker", "working");
    try_1.1.variant = Some(1);
    try_1.1.activity = Some("reading".into());
    let mut parent = node("p", "todo", 1);
    parent.current_run_id = None;
    let mut x = node("x", "ready", 0);
    x.current_run_id = None;
    x.parent_id = Some("p".into());
    let mut d = Data {
        nodes: vec![parent, x.clone()],
        runs: [try_1].into(),
        evals: ["x".to_owned()].into(),
        ..Data::default()
    };
    let says = |d: &Data| {
        let n = d.node("x").unwrap();
        let below = Rollup::new(d);
        let status = below.status(d, n);
        assert_eq!(word(d, n, status), "正在评测");
        standing(d, n, status, below.doing(n, status), None).unwrap()
    };
    assert_eq!(says(&d), "正在评测");
    // Between a version's work and its check, no agent is there.
    d.runs.clear();
    assert_eq!(says(&d), "正在评测");
    let below = Rollup::new(&d);
    let parent = d.node("p").unwrap();
    assert_eq!(below.status(&d, parent), Status::Running);
    assert_eq!(below.at(parent).map(|(n, _)| n.id.as_str()), Some("x"));
    // One that only compares with work that is done leaves the task done.
    d.nodes[1].display_state = "done".into();
    assert_eq!(Status::of(&d, d.node("x").unwrap()), Status::Done);
}
