//! A page the person gave in the chat (a ticket, a design) and that Quoll left out of the task it
//! made of it: its agents never heard of it, and the person did not find it on the task (Luke,
//! 12/31). Its instructions say to put them into the brief; this looks, and the answer to the new task
//! names them. Only a hint, once for each page: refused, a task had to be made twice for a page that
//! was about something else (real Claude, 1/1).

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{CaptainMessageKind, Core, Origin, Task};
use captain_protocol::links::{Link, links_in};
use captain_protocol::{CaptainError, Role};

use super::Tasks;
use crate::clock::ms_from_iso;
use crate::domain::Call;
use crate::run_control::short_id;

/// A ticket is talked through before there is a task for it: longer ago, it was about another.
const SAID_MS: i64 = 24 * 60 * 60_000;
/// Pages in one hint, those given last.
const MOST: usize = 10;

/// The pages Quoll was told of.
#[derive(Debug, Default)]
pub(super) struct Asked(Mutex<HashSet<String>>);

impl Asked {
    /// Those of `links` not told of before.
    fn new_ones(&self, links: Vec<Link>) -> Vec<Link> {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let new = links.into_iter().filter(|l| m.insert(l.page().to_owned()));
        new.collect()
    }
}

/// The pages the person gave lately that no task names.
fn left_out(c: &Core, now: i64) -> Result<Vec<Link>, CaptainError> {
    let page = c.captain_history(&CaptainHistoryParams {
        cursor: None,
        limit: Some(100),
    })?;
    let said: Vec<&str> = page
        .items
        .iter()
        .filter(|m| m.origin == Origin::User && m.kind == CaptainMessageKind::UserText)
        .filter(|m| ms_from_iso(&m.created_at).is_some_and(|at| now - at < SAID_MS))
        .map(|m| m.body.as_str())
        .collect();
    let mut given = links_in(&said.join("\n\n"));
    if given.is_empty() {
        return Ok(given);
    }
    let nodes = c.task_nodes()?;
    given.retain(|l| {
        let named = |n: &captain_core::TaskNode| {
            let t = &n.task;
            [&t.title, &t.brief, &t.acceptance]
                .iter()
                .any(|text| text.contains(l.page()))
        };
        !nodes.values().any(named)
    });
    Ok(given.split_off(given.len().saturating_sub(MOST)))
}

impl Tasks {
    /// What to tell Quoll about the task it just made, when a page the person gave is on no task.
    pub(super) fn pages_left_out(&self, task: &Task, call: &Call) -> Option<String> {
        if call.caller.kind != Role::Captain || call.opts.dry_run {
            return None;
        }
        let now = self.rt.clock.now_ms();
        let left = match self.store.query(|c| left_out(c, now)) {
            Ok(left) => self.linked.new_ones(left),
            // The task is made: that is what was asked.
            Err(e) => {
                tracing::debug!(error = %e, "could not look for pages a new task leaves out");
                return None;
            }
        };
        if left.is_empty() {
            return None;
        }
        let rows: Vec<String> = left.iter().map(|l| format!("\n- {}", l.url)).collect();
        Some(format!(
            "The task is made. The person gave these pages in the chat, and no task names them:{}\nIs this task about one of them? Then add it to the brief as `[<its title>](<its address>)` with `capi task set {} --brief '<the whole brief>' --expect-version {}`, so that the person finds it on the task and its agents open it. If not, go on: nothing is needed.",
            rows.concat(),
            short_id(&task.id),
            task.version,
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::CallOptions;
    use crate::testkit::Harness;
    use captain_core::{AddMessageParams, RunRole};

    const TICKET: &str = "https://acme.atlassian.net/browse/ABC-123";

    async fn makes(h: &Harness, title: &str, brief: &str) -> Value {
        let quoll = h.agent(RunRole::Captain, None);
        let p = json!({"title": title, "brief": brief, "verify": "tests"});
        let made = h.call_as(&quoll, "task.create", p, CallOptions::default());
        made.await.unwrap()
    }

    fn says(h: &Harness, body: &str) {
        let quoll = h.agent(RunRole::Captain, None);
        let p = AddMessageParams {
            run_id: quoll.run.as_ref().unwrap().id.clone(),
            turn_id: "turn".into(),
            kind: CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin: Origin::User,
            ok: None,
        };
        h.store
            .command_as("user", |c, ctx| c.captain_add_message(ctx, &p))
            .unwrap();
    }

    #[tokio::test]
    async fn a_task_is_made_and_a_page_it_leaves_out_is_named_once() {
        let h = Harness::new(true).await;
        says(&h, &format!("看看 {TICKET}，先聊聊"));
        says(&h, "好，做吧");
        let made = makes(&h, "Stay in", "Seven days.").await;
        let hint = made["hint"].as_str().unwrap();
        assert!(hint.contains(TICKET), "{hint}");
        assert_eq!(made["task"]["brief"], "Seven days.");
        // It was about something else.
        let next = makes(&h, "Log out", "At once.").await;
        assert_eq!(next["hint"], Value::Null);
    }

    #[tokio::test]
    async fn a_page_that_a_task_names_is_not_named() {
        let h = Harness::new(true).await;
        says(&h, &format!("{TICKET} 做一下"));
        h.rt.clock.advance(1_000);
        let brief = format!("Seven days, see [ABC-123]({TICKET}).");
        assert_eq!(makes(&h, "Stay in", &brief).await["hint"], Value::Null);
        // The next one of the same message.
        assert_eq!(makes(&h, "Log out", "At once.").await["hint"], Value::Null);
    }

    #[tokio::test]
    async fn a_page_of_days_ago_is_not_named() {
        let h = Harness::new(true).await;
        says(&h, &format!("{TICKET} 有意思"));
        h.rt.clock.advance(SAID_MS);
        assert_eq!(
            makes(&h, "Stay in", "Seven days.").await["hint"],
            Value::Null
        );
    }
}
