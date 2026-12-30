use super::*;
use crate::store::model::{Ask, Run, WaitsFor};
use crate::ui::language::set_for_this_thread;
use crate::views::sidebar::rollup::Rollup;
use crate::views::status::done_of;
use crate::views::task::fixtures::{dep, get, tree};

fn both(d: &Data, id: &str) -> (Option<String>, Option<String>) {
    let n = get(d, id);
    let below = Rollup::new(d);
    let status = below.status(d, n);
    let doing = below.doing(n, status);
    let zh = standing(d, n, status, doing, done_of(d, n));
    set_for_this_thread(Some(true));
    let en = standing(d, n, status, doing, done_of(d, n));
    set_for_this_thread(None);
    (zh, en)
}

fn says(d: &Data, id: &str, zh: &str, en: &str) {
    assert_eq!(both(d, id), (Some(zh.to_owned()), Some(en.to_owned())));
}

fn set(d: &mut Data, id: &str, state: &str) {
    for n in d.nodes.iter_mut().filter(|n| n.id == id) {
        n.display_state = state.into();
    }
}

fn ask(task: &str, kind: &str) -> Ask {
    Ask {
        id: "a".into(),
        task_id: Some(task.into()),
        kind: kind.into(),
        state: "open".into(),
        ..Ask::default()
    }
}

#[test]
fn a_task_says_how_far_it_is_and_nothing_once_done() {
    let mut d = tree();
    d.nodes[0].badges.total = 2;
    says(&d, "t_1", "还没开始", "Not started");
    set(&mut d, "t_1", "running");
    set(&mut d, "t_2", "done");
    says(&d, "t_1", "进行中 · 1/2", "Working · 1/2");
    set(&mut d, "t_1", "failed");
    says(&d, "t_1", "失败 · 1/2", "Failed · 1/2");
    set(&mut d, "t_1", "done");
    assert_eq!(both(&d, "t_1"), (None, None));
    set(&mut d, "t_1", "verify");
    says(&d, "t_1", "验收中", "Verifying");
    let mut now = |minutes, at: Option<(&str, i64)>| {
        let at = at.map(|(what, n)| (what.to_owned(), n));
        d.checking.insert("t_1".into(), CheckNow { minutes, at });
        both(&d, "t_1").0.unwrap()
    };
    assert_eq!(now(0, None), "验收中");
    assert_eq!(now(0, Some(("make", 0))), "验收中 · make");
    assert_eq!(
        now(21, Some(("make test", 6))),
        "验收中 · 21 分钟 · make test（6 分钟）"
    );
}

#[test]
fn work_says_what_kind_it_is_once_that_shows() {
    let mut d = tree();
    d.nodes[0].badges.total = 2;
    set(&mut d, "t_1", "running");
    for (activity, zh, en) in [
        ("coding", "正在写代码 · 0/2", "Writing code · 0/2"),
        ("testing", "正在测试 · 0/2", "Running tests · 0/2"),
        ("debugging", "正在排查问题 · 0/2", "Debugging · 0/2"),
        ("reading", "正在看代码 · 0/2", "Reading · 0/2"),
        (
            "answering",
            "正在回复评论 · 0/2",
            "Replying to comments · 0/2",
        ),
        ("juggling", "进行中 · 0/2", "Working · 0/2"),
    ] {
        let run = Run {
            id: "r".into(),
            task_id: Some("t_2".into()),
            role: "worker".into(),
            state: "working".into(),
            activity: Some(activity.into()),
            ..Run::default()
        };
        d.runs.insert("r".into(), run);
        says(&d, "t_1", zh, en);
    }
}

/// Luke, 12/29: a subtask that was done said "Working" while its agent answered his comments.
#[test]
fn a_subtask_whose_agent_answers_comments_says_so() {
    let mut d = tree();
    set(&mut d, "t_2", "running");
    let mut run = Run {
        id: "r".into(),
        task_id: Some("t_2".into()),
        role: "worker".into(),
        state: "working".into(),
        activity: Some("answering".into()),
        ..Run::default()
    };
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_2") {
        n.current_run_id = Some("r".into());
    }
    let says = |d: &Data| word(d, get(d, "t_2"), Status::Running);
    d.runs.insert("r".into(), run.clone());
    assert_eq!(says(&d), "回复评论");
    run.activity = Some("coding".into());
    d.runs.insert("r".into(), run);
    assert_eq!(says(&d), Status::Running.label());
}

/// "Not running" beside a task they had stopped themselves (real Claude, 12/25).
#[test]
fn a_task_the_person_stopped_says_so() {
    let mut d = tree();
    let run = Run {
        id: "r".into(),
        task_id: Some("t_3".into()),
        role: "worker".into(),
        state: "killed".into(),
        last_signal: Some("person:stop".into()),
        ..Run::default()
    };
    d.runs.insert("r".into(), run);
    let node = d.nodes.iter_mut().find(|n| n.id == "t_3").unwrap();
    node.current_run_id = Some("r".into());
    for status in [Status::Idle, Status::Todo] {
        let said = |d: &Data| standing(d, get(d, "t_3"), status, None, None);
        assert_eq!(said(&d).as_deref(), Some("你停掉了"));
        d.runs.get_mut("r").unwrap().last_signal = Some("process:exit".into());
        assert_eq!(said(&d).as_deref(), Some("没人在做"));
        d.runs.get_mut("r").unwrap().last_signal = Some("person:stop".into());
    }
}

#[test]
fn a_task_nobody_is_at_says_so_and_what_is_left() {
    let mut d = tree();
    d.nodes[0].badges.total = 2;
    let idle = |d: &Data, id| standing(d, get(d, id), Status::Idle, None, done_of(d, get(d, id)));
    assert_eq!(idle(&d, "t_1").as_deref(), Some("没人在做 · 还剩 2 个"));
    assert_eq!(idle(&d, "t_3").as_deref(), Some("没人在做"));
    // The next one starts by itself, seconds from now.
    set(&mut d, "t_3", "ready");
    assert_eq!(idle(&d, "t_1").as_deref(), Some("等着开始 · 还剩 2 个"));
    set(&mut d, "t_2", "done");
    set(&mut d, "t_3", "done");
    set(&mut d, "t_1", "running");
    assert_eq!(idle(&d, "t_1").as_deref(), Some("没人在做"));
    // Taken up again after it was finished: "进行中 · 2/2" for good (12/24).
    set(&mut d, "t_1", "todo");
    says(&d, "t_1", "等你说还缺什么", "Say what is missing");
    assert_eq!(tone(Status::Idle, Delivery::Over), Tone::Muted);
}

#[test]
fn what_waits_for_the_person_says_for_what() {
    let mut d = tree();
    d.loose_asks = vec![ask("t_3", "plan_review")];
    says(&d, "t_3", "等你处理 · 看计划", "Needs you · review plan");
    // The task above it only has something inside that asks.
    says(&d, "t_1", "等你处理", "Needs you");
    d.loose_asks = vec![ask("t_3", "permission")];
    says(&d, "t_3", "等你处理 · 要你批准", "Needs you · permission");
    d.loose_asks = vec![ask("t_3", "question")];
    says(&d, "t_3", "等你处理 · 回答问题", "Needs you · question");
    // The daemon asks nothing there: a conflict, a check that could not start.
    d.loose_asks = vec![ask("t_3", "stuck")];
    says(&d, "t_3", "等你处理 · 看卡片", "Needs you · see the card");
}

/// "Failed" stood in the sidebar where the card said that nothing had (real run, 12/25).
#[test]
fn a_check_that_only_could_not_look_did_not_fail() {
    let mut d = tree();
    let body =
        |line: &str| format!("Verification of \"t\" partial (1/2):\n{line}\n- [pass] builds");
    let mut a = ask("t_3", "verify_fail");
    a.body = body("- [unchecked] opens: no browser");
    d.loose_asks = vec![a.clone()];
    says(
        &d,
        "t_3",
        "等你处理 · 没法全部验收",
        "Needs you · Couldn't check everything",
    );
    a.body = body("- [fail] opens: a blank page");
    d.loose_asks = vec![a];
    says(&d, "t_3", "等你处理 · 验收没过", "Needs you · check failed");
}

/// "还没开始" on a task whose agent the person had just stopped (12/24).
#[test]
fn a_task_whose_agent_was_stopped_did_start() {
    let mut d = tree();
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_3") {
        n.current_run_id = None;
        n.display_state = "todo".into();
    }
    d.runs.clear();
    says(&d, "t_3", "还没开始", "Not started");
    let run = Run {
        id: "r_9".into(),
        task_id: Some("t_3".into()),
        role: "worker".into(),
        state: "exited".into(),
        ..Run::default()
    };
    d.runs.insert("r_9".into(), run);
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_3") {
        n.current_run_id = Some("r_9".into());
    }
    says(&d, "t_3", "没人在做", "Not running");
}

/// "回答问题" on work that could not be pushed, where nobody asked anything (12/24).
#[test]
fn trouble_the_daemon_tells_of_is_no_question() {
    let mut d = tree();
    d.loose_asks = vec![ask("t_3", "event")];
    d.loose_asks[0].body = "Task t_3 \"x\" passed verification. Could not push captain/t_3 to origin: fatal: no access".into();
    says(
        &d,
        "t_3",
        "等你处理 · 没能交付",
        "Needs you · Not delivered",
    );
    d.loose_asks[0].body = "Blue or green?".into();
    says(&d, "t_3", "等你处理 · 回答问题", "Needs you · question");
}

#[test]
fn a_task_names_what_it_waits_for() {
    let mut d = tree();
    set(&mut d, "t_3", "blocked");
    says(&d, "t_3", "等待中", "Waiting");
    // What holds the task above it holds this one too.
    let above = get(&d, "t_3").parent_id.clone().unwrap();
    d.deps.push(dep("t_4", &above));
    says(&d, "t_3", "等「任务t_4」", "Waits for “任务t_4”");
    d.deps.clear();
    for n in d.nodes.iter_mut().filter(|n| n.id == above) {
        n.intent = "blocked".into();
    }
    says(&d, "t_3", "上级任务已暂停", "The task above is paused");
    d.deps.push(dep("t_2", "t_3"));
    says(&d, "t_3", "等「任务t_2」", "Waits for “任务t_2”");
    d.deps.push(dep("t_4", "t_3"));
    says(
        &d,
        "t_3",
        "等「任务t_2」和另外 1 个",
        "Waits for “任务t_2” and 1 more",
    );
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_2") {
        n.intent = "done".into();
    }
    says(&d, "t_3", "等「任务t_4」", "Waits for “任务t_4”");
    // It goes on, and handed on what this one needs.
    d.deps[1].handed_on = Some(true);
    assert!(waits_for(&d, get(&d, "t_3")).is_none());
    // "Once I have merged that": done is not enough.
    d.deps[1].until_merged = Some(true);
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_4") {
        n.intent = "done".into();
    }
    says(
        &d,
        "t_3",
        "等「任务t_4」合并",
        "Waits until “任务t_4” is merged",
    );
}

#[test]
fn one_that_ended_its_turn_until_another_is_done_names_that_one() {
    let mut d = tree();
    let run = Run {
        id: "r".into(),
        task_id: Some("t_3".into()),
        role: "worker".into(),
        state: "idle".into(),
        ..Run::default()
    };
    d.runs.insert("r".into(), run);
    let node = d.nodes.iter_mut().find(|n| n.id == "t_3").unwrap();
    node.current_run_id = Some("r".into());
    let mut on = dep("t_4", "t_3");
    on.handed_on = Some(true);
    d.deps.push(on);
    let idle = |d: &Data| standing(d, get(d, "t_3"), Status::Idle, None, None).unwrap();
    assert_eq!(idle(&d), "等「任务t_4」做完");
    assert_eq!(word(&d, get(&d, "t_3"), Status::Idle), "等待中");
    // Nobody tells a stopped one.
    d.runs.get_mut("r").unwrap().state = "exited".into();
    assert_eq!(idle(&d), "没人在做");
    d.runs.get_mut("r").unwrap().state = "idle".into();
    let first = d.nodes.iter_mut().find(|n| n.id == "t_4").unwrap();
    first.intent = "done".into();
    assert_eq!(idle(&d), "没人在做");
}

#[test]
fn a_plan_changed_after_it_was_handed_in_says_so() {
    let mut d = tree();
    let status = Status::Planning;
    let words = |d: &Data| standing(d, get(d, "t_3"), status, None, None);
    assert_eq!(words(&d).as_deref(), Some("正在写计划"));
    d.loose_asks = vec![ask("t_3", "plan_review")];
    assert_eq!(words(&d).as_deref(), Some("正在改计划"));
}

/// Nobody works in the plan, and the one task that is next waits for a PR of another task.
#[test]
fn a_plan_with_nobody_at_work_names_what_it_waits_for() {
    let mut d = tree();
    d.nodes
        .push(crate::views::task::fixtures::node("t_9", None));
    set(&mut d, "t_2", "done");
    set(&mut d, "t_4", "done");
    d.nodes[0].badges.total = 3;
    let n = get(&d, "t_1").clone();
    let idle = |d: &Data| standing(d, &n, Status::Idle, None, Some((1, 2))).unwrap();
    assert_eq!(idle(&d), "没人在做 · 还剩 1 个");
    d.deps.push(Dep {
        until_merged: Some(true),
        ..dep("t_9", "t_3")
    });
    assert_eq!(idle(&d), "等「任务t_9」合并 · 还剩 1 个");
    assert_eq!(word(&d, &n, Status::Idle), "等待中");
    // One subtask that waits for another of the same plan is no reason.
    d.deps = vec![dep("t_2", "t_3")];
    assert_eq!(idle(&d), "没人在做 · 还剩 1 个");
    assert_eq!(word(&d, &n, Status::Idle), "没人在做");
    set(&mut d, "t_3", "ready");
    assert_eq!(word(&d, &n, Status::Idle), "等着开始");
}

/// Its plan was just approved, and it waits for a free place: the agent that wrote the plan is gone,
/// and "Not running" read as if somebody had to do something.
#[test]
fn a_task_whose_plan_was_just_approved_has_not_started() {
    let mut d = tree();
    d.runs.clear();
    let run = |role: &str| Run {
        id: "r_1".into(),
        task_id: Some("t_3".into()),
        role: role.into(),
        state: "exited".into(),
        ..Run::default()
    };
    set(&mut d, "t_3", "ready");
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_3") {
        n.leader_run_id = Some("r_1".into());
        n.current_run_id = None;
        n.child_count = 0;
    }
    d.runs.insert("r_1".into(), run("leader"));
    says(&d, "t_3", "还没开始", "Not started");
    d.runs.insert("r_1".into(), run("worker"));
    says(&d, "t_3", "没人在做", "Not running");
}

/// Only so many agents work at once: the next task that could start said "Not started" and named no
/// reason for as long as the others took (exploratory, HS248).
#[test]
fn a_task_that_waits_for_a_free_agent_says_so() {
    let mut d = tree();
    d.runs.clear();
    set(&mut d, "t_3", "ready");
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_3") {
        (n.leader_run_id, n.current_run_id, n.child_count) = (None, None, 0);
    }
    let run = |id: &str, role: &str, state: &str| Run {
        id: id.into(),
        task_id: Some("t_9".into()),
        role: role.into(),
        state: state.into(),
        ..Run::default()
    };
    d.runs.insert("r_1".into(), run("r_1", "worker", "working"));
    d.runs.insert("r_2".into(), run("r_2", "worker", "idle"));
    d.runs.insert("r_3".into(), run("r_3", "leader", "working"));
    // An older daemon does not say how many.
    says(&d, "t_3", "还没开始", "Not started");
    d.max_workers = Some(2);
    says(&d, "t_3", "还没开始", "Not started");
    d.runs
        .insert("r_2".into(), run("r_2", "worker", "starting"));
    says(
        &d,
        "t_3",
        "排队中 · 2 个 agent 都在忙",
        "Queued · all 2 agents are busy",
    );
    assert_eq!(word(&d, get(&d, "t_3"), Status::Todo), "排队中");
    // One that waits for another task says that instead.
    set(&mut d, "t_3", "blocked");
    assert_eq!(queued(&d, get(&d, "t_3")), None);
}

/// The whole tree stood still because the person had paused one subtask, and nothing said so.
#[test]
fn a_tree_held_up_by_a_paused_subtask_names_it() {
    let mut d = tree();
    d.runs.clear();
    d.deps = vec![dep("t_2", "t_3")];
    for n in d.nodes.iter_mut().filter(|n| n.id != "t_1") {
        n.intent = "done".into();
        n.display_state = "done".into();
    }
    for n in &mut d.nodes {
        if n.id == "t_2" {
            (n.intent, n.display_state) = ("blocked".into(), "blocked".into());
        } else if n.id == "t_3" {
            (n.intent, n.display_state) = ("todo".into(), "blocked".into());
        }
    }
    let name = get(&d, "t_2").title.clone();
    let idle = |d: &Data| standing(d, get(d, "t_1"), Status::Idle, None, Some((1, 3))).unwrap();
    assert_eq!(idle(&d), format!("「{name}」已暂停 · 还剩 2 个"));
    assert_eq!(word(&d, get(&d, "t_1"), Status::Idle), "等待中");
    assert_eq!(
        held_by(&d, get(&d, "t_3")),
        Some(format!("等已暂停的「{name}」"))
    );
    // Another one goes on by itself meanwhile.
    for n in d.nodes.iter_mut().filter(|n| n.id == "t_3") {
        n.display_state = "ready".into();
    }
    assert!(!idle(&d).contains("暂停"));
}

#[test]
fn an_agent_that_only_waits_for_its_turn_does_not_read_as_working() {
    let mut d = tree();
    set(&mut d, "t_2", "running");
    let run = |id: &str, task: &str| Run {
        id: id.into(),
        task_id: Some(task.into()),
        role: "worker".into(),
        state: "working".into(),
        ..Run::default()
    };
    for (id, task) in [("r_2", "t_2"), ("r_3", "t_3")] {
        d.runs.insert(id.into(), run(id, task));
        for n in d.nodes.iter_mut().filter(|n| n.id == task) {
            n.current_run_id = Some(id.into());
        }
    }
    says(&d, "t_2", "进行中", "Working");
    let mut on = WaitsFor {
        name: "bbtest-v1".into(),
        run_id: Some("r_3".into()),
        command: None,
    };
    d.runs.get_mut("r_2").unwrap().waits_for = Some(on.clone());
    let title = get(&d, "t_3").title.clone();
    says(
        &d,
        "t_2",
        &format!("排队测试 · 等「{title}」"),
        &format!("In line for tests · after “{title}”"),
    );
    assert_eq!(word(&d, get(&d, "t_2"), Status::Running), "等待中");
    // The person runs them.
    on.run_id = None;
    d.runs.get_mut("r_2").unwrap().waits_for = Some(on);
    says(
        &d,
        "t_2",
        "排队测试 · bbtest-v1",
        "In line for tests · bbtest-v1",
    );
    // Its turn is over, and a loop of its own sleeps until a port is free.
    let mut own = WaitsFor {
        name: "Wait for port 7010".into(),
        run_id: None,
        command: Some(true),
    };
    let turns = d
        .runs
        .get_mut("r_2")
        .unwrap()
        .waits_for
        .replace(own.clone());
    says(
        &d,
        "t_2",
        "等后台命令：Wait for port 7010",
        "Waits for a command: Wait for port 7010",
    );
    assert_eq!(word(&d, get(&d, "t_2"), Status::Running), "等待中");
    own.run_id = Some("r_3".into());
    d.runs.get_mut("r_2").unwrap().waits_for = Some(own);
    says(
        &d,
        "t_2",
        &format!("等「{title}」"),
        &format!("Waits for “{title}”"),
    );
    d.runs.get_mut("r_2").unwrap().waits_for = turns;
    // Its verifier does.
    let waits = d.runs.get_mut("r_2").unwrap().waits_for.take();
    set(&mut d, "t_2", "verifying");
    let check = Run {
        role: "verifier".into(),
        waits_for: waits,
        ..run("r_4", "t_2")
    };
    d.runs.insert("r_4".into(), check);
    says(
        &d,
        "t_2",
        "排队测试 · bbtest-v1",
        "In line for tests · bbtest-v1",
    );
}

/// Red "!" beside a green "PR needs fixing" (HS288); a tick in the chat for work not in yet (HS290).
#[test]
fn finished_work_whose_pr_is_not_in_is_never_green_nor_ticked() {
    let looks = |prs| (letter(Status::Done, prs), tone(Status::Done, prs));
    assert_eq!(looks(Delivery::Over), ("✓", Tone::Success));
    assert_eq!(looks(Delivery::Open), ("◷", Tone::Muted));
    assert_eq!(looks(Delivery::Stuck), ("!", Tone::Failed));
    // Work goes on: what the PR lacks is not the news.
    assert_eq!(letter(Status::Running, Delivery::Stuck), "●");
    assert_eq!(tone(Status::Running, Delivery::Stuck), Tone::Running);
}
