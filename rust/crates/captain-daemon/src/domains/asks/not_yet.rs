//! The card of a plan that is still checked or changed. The app does not show it before that is over, but
//! the chat agent read "waits for your review" in the list and sent the person to it: they found a plan
//! page that says "nothing to approve yet", and no card (real Claude, 12/30).

use captain_adapters::ReplyLanguage;
use captain_core::{Ask, AskKind, AskState, Core, RunState};
use captain_protocol::CaptainError;

use crate::domains::plans::{planner, running_check};
use crate::domains::verify::service::answers::ACCEPT;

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

/// The person was told twice to click "Accept as is"; their button says it in Chinese (real Claude, 12/30).
const ACCEPT_ZH: &str =
    "[In the person's app the button \"Accept as is\" is called \"就这样接受\": name it so.]\n";

/// `asks` as the chat agent reads them; `app`: the language of the person's app.
pub(super) fn marked(
    c: &Core,
    asks: &mut [Ask],
    app: Option<ReplyLanguage>,
) -> Result<(), CaptainError> {
    for ask in asks {
        if app == Some(ReplyLanguage::Zh) && ask.options.iter().any(|o| o == ACCEPT) {
            ask.body.insert_str(0, ACCEPT_ZH);
        }
        if is_not_yet(c, ask)? {
            ask.body.insert_str(0, NOT_YET);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testkit;

    #[tokio::test]
    async fn a_button_is_named_as_the_person_sees_it() {
        let rt = testkit::runtime();
        let store = testkit::store(&rt);
        let p = json!({"body": "2 of 3", "options": [ACCEPT]});
        let p = serde_json::from_value(p).unwrap();
        let ask = store
            .command_as("system", |c, ctx| c.ask_create(ctx, &p))
            .unwrap()
            .ask;
        let read = |app| {
            let mut asks = [ask.clone()];
            store.query(|c| marked(c, &mut asks, app)).unwrap();
            asks[0].body.clone()
        };
        assert!(read(Some(ReplyLanguage::Zh)).contains("就这样接受"));
        assert_eq!(read(Some(ReplyLanguage::En)), "2 of 3");
        assert_eq!(read(None), "2 of 3");
    }
}
