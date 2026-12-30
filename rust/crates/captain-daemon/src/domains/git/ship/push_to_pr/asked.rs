//! The card of an agent that asked whether its commits may go to the PR.

use captain_core::domains::asks::DismissParams;
use captain_core::{Ask, AskKind, AskListParams, AskState};
use captain_protocol::{CaptainError, Role};

use super::ShipTrees;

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

impl ShipTrees {
    /// Quoll pushed `task`'s commits because the person said so in the chat: the agent's card asks for
    /// what is done, and Quoll may not close it, for it is routed to the person.
    pub(super) fn close_the_question(
        &self,
        by: Role,
        task: &str,
        url: &str,
    ) -> Result<(), CaptainError> {
        if by != Role::Captain {
            return Ok(());
        }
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
                reason: Some("Quoll pushed it: they said yes in the chat".into()),
            };
            self.store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        }
        Ok(())
    }
}
