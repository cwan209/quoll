//! A page the person gave in the chat (a ticket, a design) and that Quoll left out of the task it
//! made of it: its agents never heard of it, and the person did not find it on the task (Luke,
//! 12/31). Its instructions say to put them into the brief; this looks. Asked once for each page:
//! one that has nothing to do with the task is left out by the same command again.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{CaptainMessageKind, Core, Origin, TaskCreateParams};
use captain_protocol::links::{Link, links_in};
use captain_protocol::{CaptainError, ErrorCode, Role};

use super::Tasks;
use crate::clock::ms_from_iso;
use crate::domain::Call;

/// A ticket is talked through before there is a task for it: longer ago, it was about another.
const SAID_MS: i64 = 24 * 60 * 60_000;
/// Pages in one refusal, those given last.
const MOST: usize = 10;

/// The pages Quoll was asked about.
#[derive(Debug, Default)]
pub(super) struct Asked(Mutex<HashSet<String>>);

impl Asked {
    /// Those of `links` not asked about before.
    fn new_ones(&self, links: Vec<Link>) -> Vec<Link> {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let new = links.into_iter().filter(|l| m.insert(l.page().to_owned()));
        new.collect()
    }
}

/// The pages the person gave lately that no task names.
fn left_out(c: &Core, p: &TaskCreateParams, now: i64) -> Result<Vec<Link>, CaptainError> {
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
    let here = [Some(&p.title), p.brief.as_ref(), p.acceptance.as_ref()];
    given.retain(|l| !here.iter().flatten().any(|t| t.contains(l.page())));
    if !given.is_empty() {
        let nodes = c.task_nodes()?;
        given.retain(|l| {
            let named = |n: &captain_core::TaskNode| {
                n.task.brief.contains(l.page()) || n.task.acceptance.contains(l.page())
            };
            !nodes.values().any(named)
        });
    }
    Ok(given.split_off(given.len().saturating_sub(MOST)))
}

impl Tasks {
    /// Refuses Quoll's new task once when a page the person gave is on no task.
    pub(super) fn ask_for_links(
        &self,
        p: &TaskCreateParams,
        call: &Call,
    ) -> Result<(), CaptainError> {
        if call.caller.kind != Role::Captain || call.opts.dry_run {
            return Ok(());
        }
        let now = self.rt.clock.now_ms();
        let left = self.store.query(|c| left_out(c, p, now))?;
        let left = self.linked.new_ones(left);
        if left.is_empty() {
            return Ok(());
        }
        let rows: Vec<String> = left.iter().map(|l| format!("\n- {}", l.url)).collect();
        Err(CaptainError::new(
            ErrorCode::Validation,
            format!(
                "not created yet: the person gave these pages in the chat, and no task names them:{}",
                rows.concat()
            ),
        )
        .with_hint(
            "one that this task is about goes into its brief as `[<its title>](<its address>)`: the person finds it on the task, and its agents open it from there. Leave out one that is about something else. Then run the command again: it goes through",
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

    async fn makes(h: &Harness, title: &str, brief: &str) -> Result<Value, String> {
        let quoll = h.agent(RunRole::Captain, None);
        let p = json!({"title": title, "brief": brief, "verify": "tests"});
        let made = h.call_as(&quoll, "task.create", p, CallOptions::default());
        made.await.map_err(|e| e.message)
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
    async fn a_page_the_person_gave_is_asked_about_once() {
        let h = Harness::new(true).await;
        says(&h, &format!("看看 {TICKET}，先聊聊"));
        says(&h, "好，做吧");
        let e = makes(&h, "Stay in", "Seven days.").await.unwrap_err();
        assert!(e.contains(TICKET), "{e}");
        // It is about something else.
        makes(&h, "Stay in", "Seven days.").await.unwrap();
        makes(&h, "Log out", "At once.").await.unwrap();
    }

    #[tokio::test]
    async fn a_page_that_a_task_names_is_not_asked_about() {
        let h = Harness::new(true).await;
        says(&h, &format!("{TICKET} 做一下"));
        h.rt.clock.advance(1_000);
        let brief = format!("Seven days, see [ABC-123]({TICKET}).");
        makes(&h, "Stay in", &brief).await.unwrap();
        // The next one of the same message.
        makes(&h, "Log out", "At once.").await.unwrap();
    }

    #[tokio::test]
    async fn a_page_of_days_ago_is_not_asked_about() {
        let h = Harness::new(true).await;
        says(&h, &format!("{TICKET} 有意思"));
        h.rt.clock.advance(SAID_MS);
        makes(&h, "Stay in", "Seven days.").await.unwrap();
    }
}
