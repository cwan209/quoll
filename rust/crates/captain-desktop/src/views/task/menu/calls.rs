//! What a menu entry does: the question it asks first, then the daemon calls (the TUI's
//! `choose`, `arm` and `delete_subtree`), or the form or picker it opens.

use serde_json::{Value, json};

use super::{Item, led, live_run, subtree, subtree_live_runs};
use crate::app::routes::{Route, TaskTab};
use crate::store::model::{Data, Delivery, Dep, Node, Run};
use crate::ui::language::plural;
use crate::ui::menu::Menu as UiMenu;
use crate::views::task::editor::What;
use crate::views::task::rows::still_waits;
use crate::{t, tf};

/// One daemon call. `ok` is the notice on success.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub method: &'static str,
    pub params: Value,
    /// The daemon wants `confirmed` for calls that stop work or lose it.
    pub confirmed: bool,
    pub dry_run: bool,
    pub ok: String,
    /// An error whose message contains this counts as success (a reopened task's worker may
    /// already have been started by the scheduler).
    pub tolerate: Option<&'static str>,
}

impl Call {
    pub(crate) fn new(method: &'static str, params: Value, ok: impl Into<String>) -> Self {
        Self {
            method,
            params,
            confirmed: false,
            dry_run: false,
            ok: ok.into(),
            tolerate: None,
        }
    }

    pub(crate) const fn confirmed(mut self) -> Self {
        self.confirmed = true;
        self
    }
}

/// What a first click on an entry that stops or throws away work asks before doing it.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirm {
    pub text: String,
    pub button: &'static str,
    /// A dry run whose answer the dialog shows (what a delete would take: branches, PRs).
    pub preview: Option<Call>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Rerun,
    Child,
    Edit,
    Repo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// The new parent.
    Move,
    /// The task that must finish first.
    Dep,
}

/// What choosing an entry does once confirmed.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// In order; stop at the first failure.
    Calls(Vec<Call>),
    Form(Form),
    Pick(Pick),
    /// The trial tab's preset chooser on this task (E's tab).
    OpenTrial,
    /// The task tree's Chrome (`views::settings::browser::open`).
    OpenBrowser,
    /// The task's code in the editor (`views::task::editor::open`).
    OpenEditor(What),
    Nothing,
}

/// The question before a stop, and its button: which agent it is that stops.
fn stop(d: &Data, n: &Node) -> (String, &'static str) {
    let t = &n.title;
    // The check is another agent's: stopping this one left it running, and the notice said that
    // the run was stopped (exploratory TQ48, 12/23).
    if n.intent == "verify" {
        return (
            tf!(
                "「{t}」正在验收。这里只停干活的 agent，验收会继续。要全停，用「暂停」。",
                "“{t}” is being verified. This stops only the agent that worked on it; the check goes on. To stop both, use Pause."
            ),
            t!("只停 agent", "Stop the agent"),
        );
    }
    // The main task's own agent only waits by then: the question named "the agent", and all the
    // others worked on (exploratory HS250, 12/28).
    let on = at_work_below(d, n);
    if on > 0 {
        let agents = plural(on == 1, "agent works", "agents work");
        return (
            tf!(
                "这里只停「{t}」自己的 agent，子任务里的 {on} 个 agent 会接着做。要全停，用「暂停」。",
                "This stops only the agent of “{t}” itself; {on} {agents} on in its subtasks. To stop all, use Pause."
            ),
            t!("只停它自己的", "Stop its own agent"),
        );
    }
    (
        tf!(
            "停掉「{t}」的运行？agent 会被打断。",
            "Stop the run of “{t}”? The agent will be interrupted."
        ),
        t!("停止", "Stop"),
    )
}

/// The daemon archives a cancelled main task by itself: it was gone from the list a minute later,
/// and nothing had said so (exploratory HS257, 12/29).
fn put_away(n: &Node) -> &'static str {
    if n.parent_id.is_some() {
        return "";
    }
    t!(
        "过一会儿会自动归档，能从归档页恢复。",
        "It goes to the archive by itself a little later; you can restore it there."
    )
}

/// The question to ask before `item` runs, or None to run it straight away.
#[must_use]
pub fn confirm(d: &Data, n: &Node, item: Item) -> Option<Confirm> {
    let t = &n.title;
    let live = live_run(d, n).is_some();
    let ask = |text: String, button| {
        Some(Confirm {
            text,
            button,
            preview: None,
        })
    };
    // Name what goes (#604): the task, and how many subtasks go with it.
    let kids = subtree(d, &n.id).len().saturating_sub(1);
    let what = if kids > 0 {
        let s = plural(kids == 1, "subtask", "subtasks");
        tf!("「{t}」和它的 {kids} 个子任务", "“{t}” and its {kids} {s}")
    } else {
        tf!("「{t}」", "“{t}”")
    };
    let lives = subtree_live_runs(d, n).len();
    let stops = if lives > 0 {
        let runs = plural(lives == 1, "run", "runs");
        tf!("，先停掉 {lives} 个运行", ", stopping {lives} {runs} first")
    } else {
        String::new()
    };
    // The store does not know archived subtasks, so `kids` leaves them out; a delete does not.
    let archived = if kids > 0 || n.parent_id.is_none() {
        t!(
            "如果有已归档的子任务，也会一起删掉。",
            "Any archived subtasks go too. "
        )
    } else {
        ""
    };
    match item {
        Item::Stop => {
            let (text, button) = stop(d, n);
            ask(text, button)
        }
        Item::Cancel => ask(
            tf!(
                "取消{what}？{}{}{}{}{}",
                "Cancel {what}? {}{}{}{}{}",
                if lives > 0 {
                    let runs = plural(lives == 1, "run", "runs");
                    tf!(
                        "正在进行的 {lives} 个运行会被停掉。",
                        "{lives} active {runs} will be stopped. "
                    )
                } else {
                    String::new()
                },
                merged(n),
                left_open(d, n),
                waiting(d, n),
                put_away(n)
            )
            .trim_end()
            .to_owned(),
            t!("取消任务", "Cancel task"),
        ),
        Item::Done => done(d, n, live),
        Item::Verify => early_check(d, n),
        Item::Archive => ask(
            tf!(
                "归档{what}{stops}？以后能从归档页恢复，没提交的改动也会留着。{}{}{}",
                "Archive {what}{stops}? You can restore it from the Archive page; uncommitted changes are kept too. {}{}{}",
                left_open(d, n),
                waiting(d, n),
                unanswered(d, n)
            )
            .trim_end()
            .to_owned(),
            t!("归档", "Archive"),
        ),
        Item::Delete => Some(Confirm {
            text: tf!(
                "彻底删除{what}{stops}？{archived}删掉的任务和记录不能恢复。{}{}{}",
                "Delete {what} for good{stops}? {archived}The task and its history can't be restored. {}{}{}",
                merged(n),
                left_open(d, n),
                waiting(d, n)
            )
            .trim_end()
            .to_owned(),
            button: t!("彻底删除", "Delete for good"),
            // With live runs the daemon refuses the dry run; the runs are stopped first anyway.
            preview: (lives == 0).then(|| Call {
                dry_run: true,
                ..Call::new("task.delete", json!({"id": n.id}), "")
            }),
        }),
        _ => None,
    }
}

/// Asks before marking `n` done when that stops an agent or leaves subtasks unfinished.
fn done(d: &Data, n: &Node, live: bool) -> Option<Confirm> {
    let t = &n.title;
    let open = open_below(d, n);
    let subtasks = plural(open == 1, "subtask", "subtasks");
    let text = if open > 0 {
        tf!(
            "「{t}」还有 {open} 个子任务没做完，仍然标为完成？正在跑的 agent 会停下，剩下的不再开始；没做完的改动留在各自的分支上，不会交付。",
            "“{t}” has {open} unfinished {subtasks}. Mark it done anyway? Running agents stop and the rest never start; unfinished changes stay on their own branches and are not delivered."
        )
    } else if live {
        tf!(
            "把「{t}」标为完成？正在进行的运行会被停掉。",
            "Mark “{t}” done? Its active run will be stopped."
        )
    } else {
        return None;
    };
    Some(Confirm {
        text,
        button: t!("标为完成", "Mark done"),
        preview: None,
    })
}

/// A pass does not finish a task whose subtasks are open, and nothing said why it stayed to do.
fn early_check(d: &Data, n: &Node) -> Option<Confirm> {
    let (t, open) = (&n.title, open_below(d, n));
    let subtasks = plural(open == 1, "subtask", "subtasks");
    (open > 0).then(|| Confirm {
        text: tf!(
            "「{t}」还有 {open} 个子任务没做完，现在就验收？只检查已经合进来的改动；通过了任务也不会变成完成，子任务都做完后会再验收一次。",
            "“{t}” has {open} unfinished {subtasks}. Verify now? Only changes merged so far are checked; even a pass does not finish the task, which is verified again once all subtasks are done."
        ),
        button: t!("开始验收", "Verify"),
        preview: None,
    })
}

/// Subtasks at any depth that end unfinished when `n` is marked done. A draft nobody started was
/// never part of the work.
fn open_below(d: &Data, n: &Node) -> usize {
    subtree(d, &n.id)
        .into_iter()
        .filter(|x| x.id != n.id && !matches!(x.intent.as_str(), "done" | "cancelled"))
        .filter(|x| x.phase != "draft" || live_run(d, x).is_some())
        .count()
}

/// Quoll looks after the PRs of tasks that are there. The button put one away in one click, and when
/// its CI failed later no agent and no card said so (exploratory HS292, 12/30).
fn left_open(d: &Data, n: &Node) -> &'static str {
    if delivered(d, n) {
        return "";
    }
    t!(
        "它的 PR 还没合并，以后 CI 没过、有冲突都没人管了。",
        "Its PR is not merged: nobody will look after failed checks or conflicts any more. "
    )
}

fn delivered(d: &Data, n: &Node) -> bool {
    let all = subtree(d, &n.id);
    all.iter().all(|x| d.delivery(&x.id) == Delivery::Over)
}

/// Archiving closes the questions the person has not answered, and restoring does not bring them
/// back (exploratory test 12/23). What Captain itself put on a card is no question.
fn unanswered(d: &Data, n: &Node) -> String {
    let going = subtree(d, &n.id);
    let asked = d
        .all_asks()
        .filter(|a| a.kind == "question" && a.author != "system")
        .filter(|a| going.iter().any(|x| a.task_id.as_ref() == Some(&x.id)))
        .count();
    if asked == 0 {
        return String::new();
    }
    tf!(
        "还没回答的 {asked} 个问题会关掉，恢复后不回来。",
        "Questions still open ({asked}) are closed and do not come back."
    )
}

/// A finished subtask's changes are in its parent's branch already (V7). Whether these are is only
/// known to the daemon, which says so afterwards (`still_ships`).
fn merged(n: &Node) -> &'static str {
    if n.parent_id.is_none() || (n.intent != "done" && n.verdict.is_none()) {
        return "";
    }
    t!(
        "已经合进上级任务的改动不会撤掉。",
        "Changes already merged into its parent task stay. "
    )
}

/// Tasks that begin once `n` is cancelled, archived or deleted, since they waited only for it or for
/// something in it (#670). One that waits for others too is left out: "the work starts" was wrong of
/// the last task of a plan, and one that waited for a subtask of `n` began unsaid (exploratory HS254,
/// 12/28). A subtask starts by itself; a top-level task only if it was approved from a draft
/// (scheduler `startable`), which the app can't see, so for those it says how to start one by hand.
fn waiting(d: &Data, n: &Node) -> String {
    let goes = |id: &str| d.is_under(id, &n.id);
    let waits = |b: &Node, inside: bool| {
        let one = |x: &&Dep| x.blocked_id == b.id && goes(&x.blocker_id) == inside;
        d.deps.iter().filter(one).any(|x| still_waits(d, x))
    };
    let (subtasks, roots): (Vec<&Node>, Vec<&Node>) = (d.nodes.iter())
        .filter(|b| waits(b, true) && !waits(b, false) && !goes(&b.id))
        .partition(|b| b.parent_id.is_some());
    let names = |v: &[&Node]| {
        v.iter()
            .map(|b| tf!("「{}」", "“{}”", b.title))
            .collect::<Vec<_>>()
            .join(t!("、", ", "))
    };
    let wait = |v: &[&Node]| plural(v.len() == 1, "waits for it", "wait for it");
    let mut out = String::new();
    if !subtasks.is_empty() {
        let wait = wait(&subtasks);
        out += &tf!(
            "{}在等它，会马上开始。",
            "{} {wait} and will start right away. ",
            names(&subtasks)
        );
    }
    if !roots.is_empty() {
        let wait = wait(&roots);
        out += &tf!(
            "{}在等它，之后不用再等；没自己开始就右键「启动运行」。",
            "{} {wait}, but not after this; if nothing starts by itself, use Start run in the menu. ",
            names(&roots)
        );
    }
    out
}

/// How many agents are in a turn on the subtasks of `n`.
fn at_work_below(d: &Data, n: &Node) -> usize {
    let below = |r: &&Run| r.at_work() && r.task_id.as_ref() != Some(&n.id);
    subtree_live_runs(d, n).into_iter().filter(below).count()
}

/// A pause and a "done" stop no eval, which could not go on later: the notice said "its agents stop",
/// and all versions worked on (exploratory HS286, 12/30).
fn eval_goes_on(d: &Data, n: &Node) -> String {
    let below = subtree(d, &n.id);
    let Some(on) = below.iter().find(|x| d.evals.contains(&x.id)) else {
        return String::new();
    };
    let page = TaskTab::Result.name(Route::has_overview(d, &on.id));
    tf!(
        "。评测不会停：要停就到「{page}」页的「评测」",
        ". Its eval goes on: stop it under Eval on the {page} page"
    )
}

fn paused(d: &Data, n: &Node) -> &'static str {
    if subtree_live_runs(d, n).iter().all(|r| r.variant.is_some()) {
        t!(
            "已暂停，不会自动开始。点「继续」接着做",
            "paused; it won't start by itself. Click Resume to go on"
        )
    } else {
        t!(
            "已暂停，agent 会停下。点「继续」接着做",
            "paused; its agents stop. Click Resume to go on"
        )
    }
}

/// What `item` does on `n`, once confirmed.
#[must_use]
pub fn action(d: &Data, n: &Node, item: Item) -> Action {
    let t = &n.title;
    let update = |patch: Value, ok: String| {
        Action::Calls(vec![Call::new(
            "task.update",
            json!({"id": n.id, "expectVersion": n.version, "patch": patch}),
            ok,
        )])
    };
    let intent = |to: &str, ok: &str| {
        // The daemon stops a done or cancelled task's runs; say so, it surprised on the Mac mini.
        let stops = if live_run(d, n).is_some() && matches!(to, "done" | "cancelled") {
            t!(
                "，正在进行的运行会被停掉",
                "; its active run will be stopped"
            )
        } else {
            ""
        };
        let on = match to {
            "done" | "blocked" => eval_goes_on(d, n),
            _ => String::new(),
        };
        update(
            json!({"intent": to}),
            tf!("「{t}」{ok}{stops}{on}", "“{t}”: {ok}{stops}{on}"),
        )
    };
    match item {
        Item::Approve => Action::Calls(vec![Call::new(
            "plan.approve",
            json!({"id": n.id, "expectVersion": n.version}),
            tf!("已批准「{t}」", "Approved “{t}”"),
        )]),
        Item::Start => Action::Calls(vec![Call::new(
            "run.start",
            start_params(d, n),
            tf!("已启动「{t}」", "Started “{t}”"),
        )]),
        Item::Stop => live_run(d, n).map_or(Action::Nothing, |r| {
            Action::Calls(vec![
                Call::new(
                    "run.stop",
                    json!({"id": r.id}),
                    if n.intent == "verify" {
                        tf!(
                            "已停止「{t}」的 agent，验收继续",
                            "Stopped the agent of “{t}”; the check goes on"
                        )
                    } else if at_work_below(d, n) > 0 {
                        tf!(
                            "已停止「{t}」自己的 agent，子任务接着做",
                            "Stopped the agent of “{t}” itself; its subtasks go on"
                        )
                    } else {
                        tf!("已停止「{t}」的运行", "Stopped the run of “{t}”")
                    },
                )
                .confirmed(),
            ])
        }),
        Item::Verify => Action::Calls(vec![Call::new(
            "task.verify",
            json!({"id": n.id}),
            tf!(
                "开始验收「{t}」，结果进树和等你处理",
                "Verifying “{t}”; the result goes to the tree and Needs you"
            ),
        )]),
        Item::Rerun => Action::Form(Form::Rerun),
        Item::Child => Action::Form(Form::Child),
        Item::Edit => Action::Form(Form::Edit),
        Item::Repo => Action::Form(Form::Repo),
        Item::Eval => Action::OpenTrial,
        Item::Browser => Action::OpenBrowser,
        Item::Editor => Action::OpenEditor(What::Change),
        Item::Folder => Action::OpenEditor(What::Folder),
        Item::Move => Action::Pick(Pick::Move),
        Item::Dep => Action::Pick(Pick::Dep),
        Item::Done => intent("done", t!("标为完成", "marked done")),
        Item::Blocked => intent("blocked", paused(d, n)),
        Item::Resume => Action::Calls(resume(d, n)),
        Item::Cancel => intent("cancelled", t!("已取消", "cancelled")),
        Item::Reopen => intent("todo", t!("重新打开", "reopened")),
        Item::Archive => Action::Calls(vec![archive(n)]),
        Item::Delete => {
            // The daemon refuses to delete a subtree with live runs: stop them, then delete.
            let mut calls: Vec<Call> = subtree_live_runs(d, n)
                .into_iter()
                .map(|r| Call::new("run.stop", json!({"id": r.id, "force": true}), "").confirmed())
                .collect();
            // Not forced: uncommitted work makes the daemon refuse, and `leftovers` asks about it.
            calls.push(
                Call::new(
                    "task.delete",
                    json!({"id": n.id}),
                    tf!("已彻底删除「{t}」", "Deleted “{t}” for good"),
                )
                .confirmed(),
            );
            Action::Calls(calls)
        }
    }
}

/// A paused tree goes on as a whole: the scheduler brings back its leader and its workers. A task the
/// person had started by hand is not the scheduler's to start, so its agent is asked for here too;
/// that one runs already is fine.
fn resume(d: &Data, n: &Node) -> Vec<Call> {
    let ok = tf!("「{}」接着做", "“{}” goes on", n.title);
    let open = Call::new(
        "task.update",
        json!({"id": n.id, "expectVersion": n.version, "patch": {"intent": "todo"}}),
        "",
    );
    let leaf = d.children(&n.id).next().is_none();
    // Its agent set it blocked and waits: the pause that stops agents was not this one. The task
    // was "todo" again, the notice said that it goes on, and the agent sat there (exploratory
    // TQ46, 12/23).
    let waits = live_run(d, n).filter(|r| leaf && r.role == "worker" && r.state == "idle");
    if let Some(run) = waits {
        let text = t!("继续做这个任务。", "Go on with this task.");
        let tell = Call::new("run.send", json!({"id": run.id, "text": text}), ok);
        return vec![open, tell];
    }
    let worked = n.current_run_id.is_some() && live_run(d, n).is_none();
    if !worked || !leaf {
        return vec![Call { ok, ..open }];
    }
    let start = Call::new("run.start", start_params(d, n), ok);
    vec![
        open,
        Call {
            tolerate: Some("already has a worker running"),
            ..start
        },
    ]
}

/// `run.start` for the agent that belongs on `n`.
pub(crate) fn start_params(d: &Data, n: &Node) -> Value {
    if led(d, n) {
        json!({"taskId": n.id, "role": "leader"})
    } else {
        json!({"taskId": n.id})
    }
}

/// The menu as `ui::menu` draws it: separators between groups, greyed entries, and the confirm
/// question on entries that stop or throw away work (the dialog runs before the pick).
#[must_use]
pub fn ui_menu(d: &Data, n: &Node) -> UiMenu {
    let mut m = UiMenu::new();
    let mut group = None;
    for e in super::entries(d, n) {
        if group.is_some_and(|g| g != e.item.group()) {
            m = m.separator();
        }
        group = Some(e.item.group());
        m = m
            .item(e.item.id(), e.item.label(), Some(e.item.key()))
            .disabled_because(e.disabled.map(str::to_owned));
        if let Some(c) = confirm(d, n, e.item) {
            m = m.confirm_with(c.text, c.button);
        }
    }
    m
}

/// Whether archiving `n` breaks nothing off: all of it is done or cancelled, its PRs are in, no agent
/// runs and no question waits.
#[must_use]
pub fn nothing_open(d: &Data, n: &Node) -> bool {
    subtree(d, &n.id)
        .iter()
        .all(|x| matches!(x.display_state.as_str(), "done" | "cancelled"))
        && delivered(d, n)
        && subtree_live_runs(d, n).is_empty()
        && unanswered(d, n).is_empty()
}

/// Uncommitted work is kept by the daemon and comes back with the task.
fn archive(n: &Node) -> Call {
    Call::new(
        "task.archive",
        json!({"id": n.id, "stopRuns": true}),
        tf!(
            "已归档「{}」（归档页能恢复）",
            "Archived “{}” (restore it from the Archive page)",
            n.title
        ),
    )
}

#[cfg(test)]
mod tests;
