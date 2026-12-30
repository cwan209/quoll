//! The card of an agent that asked whether its commits may go to the PR.

use captain_core::domains::asks::DismissParams;
use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{
    Ask, AskKind, AskListParams, AskState, CaptainMessage, CaptainMessageKind, Core, Origin,
};
use captain_protocol::{CaptainError, Role};

use super::ShipTrees;
use crate::domains::text::clip;

const LOOK_BACK: i64 = 100;
const LONGEST: usize = 200;
const QUOTED: usize = 3;

/// Whether `a` is an agent's question to the person about the PR at `url`.
fn asks_for(a: &Ask, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let text = format!("{}\n{}", a.body, a.options.join("\n"));
    let is_it = |mark: &str| {
        text.match_indices(mark)
            .any(|(at, _)| !text[at + mark.len()..].starts_with(|c: char| c.is_ascii_digit()))
    };
    a.kind == AskKind::Question
        && a.route_to == "user"
        && a.author.starts_with("run:")
        && (is_it(url) || is_it(&format!("#{number}")))
}

/// What the person wrote last in the chat, oldest first. Which of it was the yes is for the reader to see.
fn last_said(c: &Core) -> Result<Vec<String>, CaptainError> {
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    let theirs =
        |m: &&CaptainMessage| m.origin == Origin::User && m.kind == CaptainMessageKind::UserText;
    let newest = page.items.iter().rev().filter(theirs).take(QUOTED);
    let mut last: Vec<String> = newest
        .map(|m| format!("\"{}\"", clip(m.body.trim(), LONGEST).replace('\n', " ")))
        .collect();
    last.reverse();
    Ok(last)
}

impl ShipTrees {
    /// Quoll pushed `task`'s commits because the person said so in the chat: the agent's card asks for
    /// what is done, and Quoll may not close it, for it is routed to the person. Their words go with it, and into
    /// the task: told only that they had agreed, the worker asked again, and its verifier found no yes, both on a
    /// card for a PR that was merged by then (real Claude, 12/30).
    pub(super) fn close_the_question(
        &self,
        by: Role,
        task: &str,
        url: &str,
    ) -> Result<(), CaptainError> {
        if by != Role::Captain {
            return Ok(());
        }
        let number = url.rsplit('/').next().unwrap_or_default();
        let said = self.store.query(last_said)?.join(", ");
        let told = format!(
            "Quoll pushed the commits to #{number}, as the person wanted; nothing is left to push. Their last words in the chat: {said}"
        );
        self.note(task, told.clone())?;
        let open = self.store.query(|c| {
            c.ask_all(&AskListParams {
                task_id: Some(task.to_owned()),
                state: Some(AskState::Open),
                ..AskListParams::default()
            })
        })?;
        for a in open.into_iter().filter(|a| asks_for(a, url)) {
            let p = DismissParams {
                id: a.id,
                reason: Some(told.clone()),
            };
            self.store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        }
        Ok(())
    }
}
