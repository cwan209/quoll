//! The card of a plan that is still checked or changed. The app does not show it before that is over, but
//! the chat agent read "waits for your review" in the list and sent the person to it: they found a plan
//! page that says "nothing to approve yet", and no card (real Claude, 12/30).

use captain_core::{Ask, AskKind, AskState, Core, RunState};
use captain_protocol::CaptainError;

use crate::domains::plans::{planner, running_check};

const NOT_YET: &str = "[Not shown to the person yet: the plan is still being checked or changed. Do not tell them that it is ready or waits for them; it shows by itself once it is.]\n";

/// Whether the person does not see the open card `ask` yet.
pub(crate) fn is_not_yet(c: &Core, ask: &Ask) -> Result<bool, CaptainError> {
    let (AskKind::PlanReview, AskState::Open, Some(task)) = (ask.kind, ask.state, &ask.task_id)
    else {
        return Ok(false);
    };
    if running_check(c, task)?.is_some() {
        return Ok(true);
    }
    let Some(run) = planner(c, task)? else {
        return Ok(false);
    };
    let state = c.run_get(&run)?.run.state;
    Ok(matches!(state, RunState::Starting | RunState::Working))
}

/// `asks` as the chat agent reads them.
pub(super) fn marked(c: &Core, asks: &mut [Ask]) -> Result<(), CaptainError> {
    for ask in asks {
        if is_not_yet(c, ask)? {
            ask.body.insert_str(0, NOT_YET);
        }
    }
    Ok(())
}
