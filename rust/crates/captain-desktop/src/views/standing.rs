//! How a task stands, in a few words that say what goes on and what it waits for: the line under
//! its title in the sidebar and in its details. The marks alone said nothing to the person (Luke
//! 12/23), so every state but done is told in words.

use super::asks::card::Kind;
use super::asks::{daemon_text, verdict};
use super::sidebar::rollup::awaits_word;
use super::status::{Status, goes_on_below, live, only_planned};
use super::task::rows::still_waits;
use crate::store::model::{CheckNow, Data, Delivery, Dep, Node, Run};
use crate::ui::activity::Activity;
use crate::ui::tone::Tone;
use crate::{t, tf};

/// `等你处理 · 看计划`, `进行中 · 2/5`, `等「搬数据」`; None once it is done, which the tick says.
/// `status` is the one its mark shows; `count`, how many of its subtasks are done of how many, is
/// left out where that stands beside it anyway.
#[must_use]
pub fn standing(
    d: &Data,
    n: &Node,
    status: Status,
    doing: Option<Activity>,
    count: Option<(u32, u32)>,
) -> Option<String> {
    if let Some(words) = in_line(d, n, status) {
        return Some(words);
    }
    let label = match doing.filter(|_| status == Status::Running) {
        _ if evaluated(d, n, status) => word(d, n, status),
        Some(Activity::Coding) => t!("正在写代码", "Writing code"),
        Some(Activity::Testing) => t!("正在测试", "Running tests"),
        Some(Activity::Debugging) => t!("正在排查问题", "Debugging"),
        Some(Activity::Reading) => t!("正在看代码", "Reading"),
        Some(Activity::Answering) => t!("正在回复评论", "Replying to comments"),
        _ => status.label(),
    };
    let counted = || match count {
        Some((done, of)) => format!("{label} · {done}/{of}"),
        None => label.to_owned(),
    };
    Some(match status {
        Status::Done => return None,
        Status::NeedsYou => match asked(d, n) {
            Some(what) => format!("{label} · {what}"),
            None => counted(),
        },
        Status::Idle if awaits_word(d, n) => t!("等你说还缺什么", "Say what is missing").to_owned(),
        Status::Idle => {
            let label = no_one_at_it(d, n).unwrap_or_else(|| nobody(d, n).to_owned());
            match count {
                Some((done, of)) if done < of => {
                    tf!("{label} · 还剩 {} 个", "{label} · {} left", of - done)
                }
                _ => label,
            }
        }
        Status::Blocked => held_by(d, n).unwrap_or_else(|| label.to_owned()),
        // An agent was at it and was stopped: it did start.
        Status::Todo if d.run_of(n).is_some_and(|r| !only_planned(n, r)) => nobody(d, n).to_owned(),
        Status::Preparing => {
            let since = d.setting_up.get(&n.id).map(|s| CheckNow {
                minutes: s.minutes,
                at: None,
            });
            checking(label, since.as_ref())
        }
        Status::Todo => match queued(d, n) {
            Some(busy) => tf!(
                "排队中 · {busy} 个 agent 都在忙",
                "Queued · all {busy} agents are busy"
            ),
            None => label.to_owned(),
        },
        Status::Verifying => checking(label, d.checking.get(&n.id)),
        // The person has it before them already: they wrote on it, or its check found something.
        Status::Planning if handed_in(d, n) => t!("正在改计划", "Changing the plan").to_owned(),
        Status::Planning => t!("正在写计划", "Writing the plan").to_owned(),
        // A pause stops no eval.
        Status::Paused if d.evals.contains(&n.id) => {
            t!("已暂停 · 评测还在跑", "Paused · eval still running").to_owned()
        }
        Status::Running | Status::Paused | Status::Failed => counted(),
        _ => label.to_owned(),
    })
}

/// Its agent does nothing but wait for its turn: tests with Docker that only one task at a time can
/// run, or for a command of its own that sleeps in the background. "Working" said the opposite (Luke,
/// 12/28).
#[must_use]
pub fn in_line(d: &Data, n: &Node, status: Status) -> Option<String> {
    let run = match status {
        Status::Running | Status::Idle => d.run_of(n),
        // Whoever checks it: the task's own agent has nothing to do meanwhile.
        Status::Verifying => d.runs.values().find(|r| {
            let its = r.role == "verifier" && r.task_id.as_ref() == Some(&n.id);
            its && live(r) && r.waits_for.is_some()
        }),
        _ => None,
    };
    let on = run.filter(|r| live(r))?.waits_for.as_ref()?;
    let holder = on.run_id.as_ref().and_then(|id| d.runs.get(id));
    let task = holder.and_then(|r| d.node(r.task_id.as_deref()?));
    if let Some(t) = task.filter(|t| t.id != n.id) {
        let title = &t.title;
        if on.command == Some(true) {
            return Some(tf!("等「{title}」", "Waits for “{title}”"));
        }
        return Some(tf!(
            "排队测试 · 等「{title}」",
            "In line for tests · after “{title}”"
        ));
    }
    let name = &on.name;
    if on.command == Some(true) {
        return Some(tf!("等后台命令：{name}", "Waits for a command: {name}"));
    }
    Some(tf!("排队测试 · {name}", "In line for tests · {name}"))
}

/// Why nobody is at it: the person stopped its agent, or no reason to name.
fn nobody(d: &Data, n: &Node) -> &'static str {
    if d.run_of(n).is_some_and(Run::stopped_by_person) {
        t!("你停掉了", "Stopped by you")
    } else {
        Status::Idle.label()
    }
}

/// `验收中 · 21 分钟 · make test（6 分钟）`.
fn checking(label: &str, now: Option<&CheckNow>) -> String {
    let mut words = vec![label.to_owned()];
    let minutes = |n: i64| tf!("{n} 分钟", "{n} min");
    if let Some(now) = now {
        words.extend((now.minutes > 0).then(|| minutes(now.minutes)));
        words.extend(now.at.as_ref().map(|(what, n)| match n {
            0 => what.clone(),
            n => tf!("{what}（{}）", "{what} ({})", minutes(*n)),
        }));
    }
    words.join(" · ")
}

/// Its plan was handed in and still waits for the person.
#[must_use]
pub fn handed_in(d: &Data, n: &Node) -> bool {
    let mut all = d.all_asks();
    all.any(|a| a.kind == "plan_review" && a.task_id.as_deref() == Some(n.id.as_str()))
}

/// The colour of a state's words. Those of a task that does not move are as quiet as its mark, and
/// so are those of finished work whose PR is not in: "PR needs fixing" was green (exploratory HS288).
#[must_use]
pub fn tone(status: Status, prs: Delivery) -> Tone {
    match (status, prs) {
        (Status::Done, Delivery::Open) => return Tone::Muted,
        (Status::Done, Delivery::Stuck) => return Tone::Failed,
        _ => {}
    }
    match status.tone() {
        Tone::Text => Tone::Muted,
        tone => tone,
    }
}

/// The mark as a letter ([`Status::shape`]), for running text: no tick either while the PR of
/// finished work is not in.
#[must_use]
pub fn letter(status: Status, prs: Delivery) -> &'static str {
    match (status, prs) {
        (Status::Done, Delivery::Open) => "◷",
        (Status::Done, Delivery::Stuck) => "!",
        _ => status.shape(),
    }
}

/// What the task itself asks of the person; None when something below it does the asking.
fn asked(d: &Data, n: &Node) -> Option<&'static str> {
    let ask = d
        .asks()
        .find(|a| a.task_id.as_deref() == Some(n.id.as_str()))?;
    Some(match Kind::of(d, ask) {
        Kind::Permission | Kind::TerminalPermission => t!("要你批准", "permission"),
        Kind::PlanReview => t!("看计划", "review plan"),
        Kind::PickVersion => t!("选版本", "pick a version"),
        // The daemon's trouble with a task asks nothing: its card's heading says what it is.
        Kind::Question => daemon_text::said(ask)
            .map(|s| s.label)
            .filter(|l| *l != Kind::Question.label())
            .unwrap_or_else(|| match ask.kind.as_str() {
                // Nobody asks there: a conflict, a check that could not start.
                "stuck" => t!("看卡片", "see the card"),
                _ => question(),
            }),
        // No task has a card of a lookout.
        Kind::TerminalQuestion | Kind::Lookout | Kind::LookoutBlind => question(),
        // In the words of its card, which knows whether anything failed.
        Kind::VerifyFail => match verdict::read(&ask.body) {
            r if r.unread || r.unsure => r.label(),
            _ => t!("验收没过", "check failed"),
        },
        Kind::Void => t!("验收作废", "check void"),
        Kind::Blocked => t!("没做完", "not finished"),
        Kind::Handover | Kind::Interrupted | Kind::Note => t!("停下来了", "stopped"),
    })
}

fn question() -> &'static str {
    t!("回答问题", "question")
}

/// What `n` waits for itself, or else what holds the closest task above it that is held.
#[must_use]
pub fn held_by(d: &Data, n: &Node) -> Option<String> {
    let mut at = Some(n);
    // A loop in bad data must end.
    for _ in 0..64 {
        let n = at?;
        if let Some(words) = waits_for(d, n) {
            return Some(words);
        }
        at = n.parent_id.as_deref().and_then(|p| d.node(p));
        if at.is_some_and(|above| above.intent == "blocked") {
            return Some(t!("上级任务已暂停", "The task above is paused").to_owned());
        }
    }
    None
}

/// Why nobody works on `n`, when nobody has to do anything about it. Between two steps, or while a
/// model picks the lessons of the next, "Not running" read as if somebody had to (exploratory, 12/24).
#[must_use]
pub fn no_one_at_it(d: &Data, n: &Node) -> Option<String> {
    waits_in(d, n).or_else(|| goes_on_below(d, n).then(|| word(d, n, Status::Idle).to_owned()))
}

/// The one word for a row with no room for the reason. "Not running" on a part whose tasks only
/// waited for other tasks read as if it were stuck (Luke's tree, 12/25).
#[must_use]
pub fn word(d: &Data, n: &Node, status: Status) -> &'static str {
    if status == Status::Todo && queued(d, n).is_some() {
        t!("排队中", "Queued")
    } else if in_line(d, n, status).is_some()
        || (status == Status::Idle && waits_in(d, n).is_some())
    {
        Status::Blocked.label()
    } else if evaluated(d, n, status) {
        t!("正在评测", "Eval running")
    } else if status == Status::Running && d.run_of(n).is_some_and(answers) {
        t!("回复评论", "Replying")
    } else if status == Status::Idle && goes_on_below(d, n) {
        t!("等着开始", "About to start")
    } else {
        unmerged(status, d.delivery(&n.id)).unwrap_or_else(|| status.label())
    }
}

/// What is left of finished work: its PR.
#[must_use]
pub fn unmerged(status: Status, prs: Delivery) -> Option<&'static str> {
    match prs {
        Delivery::Open if status == Status::Done => Some(t!("PR 还没合并", "PR not merged yet")),
        Delivery::Stuck if status == Status::Done => Some(t!("PR 没人修", "PR needs fixing")),
        _ => None,
    }
}

/// Several agents each make a version of it: what one of them does at the moment is not the news.
fn evaluated(d: &Data, n: &Node, status: Status) -> bool {
    status == Status::Running && d.evals.contains(&n.id)
}

/// It is at the person's comments and changed no code for them: "Working" beside a finished task said
/// that its code was still being written (Luke, 12/29).
fn answers(r: &Run) -> bool {
    live(r) && r.at_work() && r.activity.as_deref() == Some("answering")
}

/// How many agents are busy, when `n` could start but every place is taken. "Not started" named no
/// reason for as long as the others took, half an hour in a plan of seven parts (exploratory HS248).
#[must_use]
pub fn queued(d: &Data, n: &Node) -> Option<usize> {
    let max = d.max_workers?;
    if n.display_state != "ready" || n.child_count > 0 || d.setting_up.contains_key(&n.id) {
        return None;
    }
    let takes_place = |r: &&Run| {
        let state = r.state.as_str();
        r.role == "worker"
            && matches!(
                state,
                "queued" | "starting" | "working" | "waiting_permission"
            )
    };
    let on_the_way = |id: &&String| {
        d.node(id)
            .is_some_and(|x| x.child_count == 0 && !d.run_of(x).is_some_and(live))
    };
    let busy = d.runs.values().filter(takes_place).count()
        + d.setting_up.keys().filter(on_the_way).count();
    (busy >= max).then_some(busy)
}

/// What holds up a task where nobody works: what it waits for, or else the first of its subtasks
/// that waits for a merge or for something outside it. "Not running" named no reason (12/24).
fn waits_in(d: &Data, n: &Node) -> Option<String> {
    let first = || held_by(d, n).or_else(|| rest_of(d, n));
    first().or_else(|| paused_below(d, n)).or_else(|| {
        let from_outside = |x: &&Dep| {
            still_waits(d, x)
                && d.is_under(&x.blocked_id, &n.id)
                && (x.until_merged == Some(true) || !d.is_under(&x.blocker_id, &n.id))
        };
        let x = d.deps.iter().find(from_outside)?;
        waits_for(d, d.node(&x.blocked_id)?)
    })
}

/// The person paused a subtask, and all the rest is done or waits for it: "Not running" on the main
/// task did not say what holds it up (exploratory HS252, 12/28).
fn paused_below(d: &Data, n: &Node) -> Option<String> {
    if goes_on_below(d, n) {
        return None;
    }
    let paused = |x: &&Node| x.intent == "blocked" && x.id != n.id && d.is_under(&x.id, &n.id);
    let title = &d.nodes.iter().find(paused)?.title;
    Some(tf!("「{title}」已暂停", "“{title}” is paused"))
}

/// The task that `n` waits for, when it is the last one and paused: nothing begins by itself then.
#[must_use]
pub fn waits_for_paused<'a>(d: &'a Data, n: &Node) -> Option<&'a Node> {
    let mut on = (d.deps.iter())
        .filter(|x| x.blocked_id == n.id && still_waits(d, x))
        .filter_map(|x| d.node(&x.blocker_id));
    let only = on.next().filter(|x| x.intent == "blocked")?;
    on.next().is_none().then_some(only)
}

/// It began on the first commit of another task, did what it could and ended its turn: its agent is
/// told when the other is done. "Not running" read as if somebody had to start it (12/26).
fn rest_of(d: &Data, n: &Node) -> Option<String> {
    // One that was stopped goes on for no news.
    d.run_of(n).filter(|r| live(r))?;
    let unfinished = |x: &&Dep| {
        x.handed_on == Some(true)
            && (d.node(&x.blocker_id))
                .is_some_and(|b| !matches!(b.intent.as_str(), "done" | "cancelled"))
    };
    let mut at = Some(n);
    // A loop in bad data must end.
    for _ in 0..64 {
        let n = at?;
        let mut on = d.deps.iter().filter(|x| x.blocked_id == n.id);
        if let Some(b) = on.find(unfinished).and_then(|x| d.node(&x.blocker_id)) {
            let title = &b.title;
            return Some(tf!("等「{title}」做完", "Waits until “{title}” is done"));
        }
        at = n.parent_id.as_deref().and_then(|p| d.node(p));
    }
    None
}

fn waits_for(d: &Data, n: &Node) -> Option<String> {
    let mut on = (d.deps.iter())
        .filter(|x| x.blocked_id == n.id && still_waits(d, x))
        .filter_map(|x| Some((d.node(&x.blocker_id)?, x.until_merged == Some(true))));
    let (first, merge) = on.next()?;
    let first = &first.title;
    if let Some(paused) = waits_for_paused(d, n) {
        let title = &paused.title;
        return Some(tf!("等已暂停的「{title}」", "Waits for paused “{title}”"));
    }
    Some(match on.count() {
        0 if merge => tf!("等「{first}」合并", "Waits until “{first}” is merged"),
        0 => tf!("等「{first}」", "Waits for “{first}”"),
        more => tf!(
            "等「{first}」和另外 {more} 个",
            "Waits for “{first}” and {more} more"
        ),
    })
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
