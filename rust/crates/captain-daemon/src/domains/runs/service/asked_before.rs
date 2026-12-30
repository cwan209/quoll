//! What was asked about a task before its agent's conversation was lost. The new agent asked the
//! same again, beside the first card, and an answer to that one reached nobody; what the person had
//! answered weeks ago it could not know (exploratory test, 12/30).

use std::fmt::Write as _;

use captain_core::domains::asks::TakeOverParams;
use captain_core::{Ask, AskKind, AskListParams, AskState, Run};
use captain_protocol::CaptainError;

use super::Runs;
use crate::domains::text::clip;
use crate::run_control::short_id;

/// The newest ones; older answers are in the work by now.
const MOST: usize = 10;
const LONGEST: usize = 800;

fn one_line(text: &str) -> String {
    clip(
        &text.split_whitespace().collect::<Vec<_>>().join(" "),
        LONGEST,
    )
}

fn by(ask: &Ask) -> &'static str {
    match ask.closed_by.as_deref() {
        Some("user") | None => "the person",
        Some(run) if run.starts_with("run:") => "the agent that leads this work",
        Some(_) => "Quoll",
    }
}

fn line(ask: &Ask) -> Option<String> {
    let asked = one_line(&ask.body);
    match (ask.state, &ask.answer) {
        (AskState::Answered, Some(a)) => Some(format!(
            "- {asked}\n  Answer from {}: {}",
            by(ask),
            one_line(a)
        )),
        (AskState::Open, _) => Some(format!(
            "- {asked}\n  Not answered yet ({}). The answer will come to you as a message.",
            short_id(&ask.id)
        )),
        _ => None,
    }
}

/// `asks`: newest first.
fn section(asks: &[Ask]) -> Option<String> {
    let mut lines: Vec<String> = asks
        .iter()
        .filter(|a| a.kind == AskKind::Question && a.author.starts_with("run:"))
        .filter_map(line)
        .take(MOST)
        .collect();
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    let mut out = String::from(
        "## What was asked before\n\nEarlier agents asked this about the task. The answers hold; do not ask any of it again.\n",
    );
    for l in lines {
        let _ = write!(out, "\n{l}");
    }
    Some(out)
}

impl Runs {
    /// `brief`, with what was asked about the task of `run`, whose conversation is gone.
    pub(super) fn with_asked_before(&self, run: &Run, brief: String) -> String {
        let Some(task) = &run.task_id else {
            return brief;
        };
        let p = AskListParams {
            task_id: Some(task.clone()),
            ..AskListParams::default()
        };
        let asks = self.store.query(|c| -> Result<Vec<Ask>, CaptainError> {
            let apart = c.runs_of_versions_not_picked(task)?;
            let mut all = c.ask_all(&p)?;
            all.retain(|a| a.run_id.as_ref().is_none_or(|r| !apart.contains(r)));
            Ok(all)
        });
        match asks {
            Ok(asks) => match section(&asks) {
                Some(s) => format!("{brief}\n\n{s}"),
                None => brief,
            },
            Err(e) => {
                tracing::warn!(task, error = %e, "could not read what was asked before");
                brief
            }
        }
    }

    /// The open questions of `run` are those of `fresh` now, which works in its place.
    pub(super) fn take_over_questions(&self, run: &Run, fresh: &Run) {
        let p = TakeOverParams {
            from: run.id.clone(),
            to: fresh.id.clone(),
        };
        if let Err(e) = self
            .store
            .command_as("system", |c, ctx| c.ask_take_over(ctx, &p))
        {
            tracing::warn!(run_id = fresh.id, error = %e, "could not hand on open questions");
        }
    }
}
