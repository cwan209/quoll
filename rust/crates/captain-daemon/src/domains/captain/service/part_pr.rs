//! A plan with one PR per subtask is for a person who wants to use, or merge, each part as it
//! comes. Nothing told them that a part was ready: Captain hears only of the whole tree, and the PR
//! was seen by whoever happened to look (one big task with real Claude, 12/23).

use captain_core::domains::tasks::{TaskTreeParams, in_another_repo};
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{Core, Task, TaskIntent, VerdictResult};
use captain_protocol::CaptainError;
use serde_json::Value;

use super::Captain;
use crate::domains::asks::goes_on::still_asked;
use crate::domains::subscriptions::pr_links::is_put_there;

/// The task and the top-level one, when it is a subtask with its own PR.
fn part(c: &Core, id: &str) -> Result<Option<(Task, Task)>, CaptainError> {
    let task = c.task_get(id)?.task.task;
    if !c.is_pr_unit(&task)? {
        return Ok(None);
    }
    let mut top = task.clone();
    while let Some(parent) = &top.parent_id {
        top = c.task_row(parent)?;
    }
    Ok(Some((task, top)))
}

/// What Captain reads when a part is done that has a PR already: it was taken up again, for a
/// conflict or a change. Told "do not merge it yet", the person never heard that they could
/// (real Claude, 12/23). Told every time, they got the same list five times in a quarter of an hour
/// (real Claude, 12/25). `left_open` adds the comments without an answer.
fn ready_again(c: &Core, id: &str) -> Result<Option<String>, CaptainError> {
    let Some((task, top)) = part(c, id)? else {
        return Ok(None);
    };
    let prs = c.artifact_list(&ArtifactListParams {
        task_id: Some(task.id),
        root_id: None,
        kind: Some("pr".into()),
    })?;
    let Some(url) = prs.iter().find(|a| !is_put_there(a)).map(|a| &a.ref_) else {
        return Ok(None);
    };
    Ok(Some(format!(
        "\"{}\", one part of \"{}\", was taken up again and is done and checked again; its PR is updated: {url}\nSend a new list of PRs (`capi captain say --pr-list`) only when something is different for the person: a PR can be merged now that your last list called not ready, another one goes first (`capi source pr {url} --json`), or what they get with this one changed; then say in a few words what. Else say nothing: new commits, adjusted tests, a merge of main or checks that still run change nothing they can do, and you hear when its checks pass or a reviewer approves. Say nothing either if that PR is merged already. No other step, except for what stands below.",
        task.title, top.title
    )))
}

pub(super) const STILL_CHECKED: &str = " The last check of the whole is not through yet, and it may find a fault in any of its PRs: call none of them ready to merge.";

/// Whether the last check of the whole that the part `id` belongs to is due, runs, or found a fault that is not
/// mended yet. "You can begin with #542 now" came 81 s before that check found a fault in #542 (real Claude,
/// 12/30). While other parts are still being made, the person may merge this one as it comes.
pub(super) fn whole_in_check(c: &Core, id: &str) -> Result<bool, CaptainError> {
    let Some((_, top)) = part(c, id)? else {
        return Ok(false);
    };
    // The person's pause may last for days.
    if !matches!(top.intent, TaskIntent::Todo | TaskIntent::Verify)
        || top.acceptance.trim().is_empty()
    {
        return Ok(false);
    }
    let last = c.verdict_list(&top.id)?.into_iter().next();
    if last.is_some_and(|v| v.result != VerdictResult::Pass) {
        return Ok(true);
    }
    let tree = c.task_tree(&TaskTreeParams {
        root_id: Some(top.id.clone()),
        ..TaskTreeParams::default()
    })?;
    let mut parts =
        (tree.nodes.iter().map(|n| &n.task)).filter(|t| t.id != top.id && t.archived_at.is_none());
    Ok(parts.all(|t| matches!(t.intent, TaskIntent::Done | TaskIntent::Cancelled)))
}

struct FirstPr {
    task_id: String,
    url: String,
    text: String,
}

/// What Captain reads when the first PR of such a subtask is on record; `None` for any other
/// artifact.
fn part_pr(c: &Core, event: &Value) -> Result<Option<FirstPr>, CaptainError> {
    let artifact = |key: &str| {
        event
            .pointer(&format!("/payload/artifact/{key}"))
            .and_then(Value::as_str)
    };
    let (Some("pr"), Some(url), Some(task_id)) =
        (artifact("kind"), artifact("ref"), artifact("taskId"))
    else {
        return Ok(None);
    };
    if matches!(artifact("createdBy"), Some("user" | "captain")) {
        return Ok(None);
    }
    let Some((task, top)) = part(c, task_id)? else {
        return Ok(None);
    };
    let why = if in_another_repo(&task) {
        "It works in another repository, so it has a PR of its own beside the task's:"
    } else {
        "The person asked for a PR per part, so"
    };
    let text = format!(
        "\"{}\", one part of \"{}\", is done and checked, and its own PR is open: {url}\n{why} add it to your list of PRs now (`capi captain say --pr-list`): the link, what they can do with this part, and which PR to merge before it if its text names one (`capi source pr {url} --json`). Has it to wait for a PR that is still open, then send no list for it now: you hear when that one is merged. No other step.",
        task.title, top.title
    );
    Ok(Some(FirstPr {
        task_id: task.id,
        url: url.to_owned(),
        text,
    }))
}

impl Captain {
    pub(super) fn part_again_news(&self, task_id: &str) -> Option<String> {
        // Its first news is still to come.
        if self.waits_untold(task_id) {
            return None;
        }
        let news = self.store.query(|c| {
            let more = if whole_in_check(c, task_id)? {
                STILL_CHECKED
            } else {
                ""
            };
            Ok(ready_again(c, task_id)?.map(|text| text + more))
        });
        news.unwrap_or_default()
    }

    pub(super) fn part_pr_news(&self, event: &Value) -> Option<String> {
        let first = self.store.query(|c| part_pr(c, event)).ok()??;
        if self.hold_part(&first.task_id, &first.url, &first.text) {
            return None;
        }
        let asked = self.store.query(|c| still_asked(c, &first.task_id));
        Some(first.text + &asked.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{part_pr, ready_again, whole_in_check};
    use crate::testkit;

    #[tokio::test]
    async fn only_the_pr_of_a_direct_subtask_with_its_own_pr_is_news() {
        let rt = testkit::runtime();
        let store = testkit::store(&rt);
        let new = |title: &str, parent: Option<&str>, own: bool| {
            let mut p = json!({"title": title, "phase": "approved", "parentId": parent});
            if own {
                p["prPerSubtask"] = json!(true);
            }
            let p = serde_json::from_value(p).unwrap();
            store
                .command_as("user", |c, ctx| c.task_create(ctx, &p))
                .unwrap()
                .task
                .id
        };
        let news = |id: &str, kind: &str| {
            let p = json!({"taskId": id, "kind": kind, "ref": "https://github.com/a/b/pull/1"});
            let p = serde_json::from_value(p).unwrap();
            let added = store
                .command_as("system", |c, ctx| c.artifact_add(ctx, &p))
                .unwrap();
            let e = json!({"payload": {"artifact": added.artifact}});
            store.query(|c| part_pr(c, &e)).unwrap().map(|f| f.text)
        };
        let top = new("Restaurant", None, true);
        let part = new("Bookings", Some(&top), false);
        let step = new("Rules", Some(&part), false);
        let again = |id: &str| store.query(|c| ready_again(c, id)).unwrap();
        assert_eq!(again(&part), None, "its first PR is news of its own");
        let told = news(&part, "pr").unwrap();
        assert!(told.contains("\"Bookings\", one part of \"Restaurant\""));
        assert!(told.contains("https://github.com/a/b/pull/1"));
        let back = again(&part).unwrap();
        assert!(back.contains("only when something is different for the person"));
        assert!(back.contains("taken up again") && back.contains("/pull/1"));
        assert_eq!(news(&part, "report"), None);
        assert_eq!(news(&step, "pr"), None);
        assert_eq!(news(&top, "pr"), None);
        assert_eq!((again(&step), again(&top)), (None, None));
        assert!(told.contains("asked for a PR per part"));
        let whole = new("One PR", None, false);
        assert_eq!(news(&new("Half", Some(&whole), false), "pr"), None);
        // Nobody asked for more than one PR there (real Claude, 12/29).
        let flag =
            json!({"title": "Flag", "phase": "approved", "parentId": whole, "repo": "/w/flags"});
        let flag = serde_json::from_value(flag).unwrap();
        let flag = store
            .command_as("user", |c, ctx| c.task_create(ctx, &flag))
            .unwrap();
        let told = news(&flag.task.id, "pr").unwrap();
        assert!(told.contains("works in another repository"));
        assert!(!told.contains("The person asked"));
    }

    #[tokio::test]
    async fn the_last_part_waits_for_the_check_of_the_whole() {
        let rt = testkit::runtime();
        let store = testkit::store(&rt);
        let new = |title: &str, parent: Option<&str>| {
            let own = parent.is_none().then_some(true);
            let p = json!({"title": title, "phase": "approved", "parentId": parent, "acceptance": "ok", "prPerSubtask": own});
            let p = serde_json::from_value(p).unwrap();
            let made = store.command_as("user", |c, ctx| c.task_create(ctx, &p));
            made.unwrap().task.id
        };
        let set = |id: &str, intent: &str| {
            let version = store.query(|c| c.task_row(id)).unwrap().version;
            let p = json!({"id": id, "expectVersion": version, "patch": {"intent": intent}});
            let p = serde_json::from_value(p).unwrap();
            store
                .command_as("user", |c, ctx| c.task_update(ctx, &p))
                .unwrap();
        };
        let waits = |id: &str| store.query(|c| whole_in_check(c, id)).unwrap();
        let top = new("Attendance", None);
        let (a, b) = (new("Roll", Some(&top)), new("Mail", Some(&top)));
        set(&a, "done");
        assert!(!waits(&a), "the other part is still being made");
        set(&b, "done");
        assert!(waits(&a) && waits(&b));
        assert!(!waits(&top));
        // It found a fault, and one part is taken up again.
        let failed = json!({"taskId": top, "stage": "verifier", "result": "fail", "passed": 0, "total": 1, "summary": "two windows"});
        let failed = serde_json::from_value(failed).unwrap();
        store
            .command_as("system", |c, ctx| c.verdict_record(ctx, &failed))
            .unwrap();
        set(&a, "todo");
        assert!(waits(&b));
        set(&top, "blocked");
        assert!(!waits(&b), "they paused it");
        set(&top, "done");
        assert!(!waits(&b));
    }
}
