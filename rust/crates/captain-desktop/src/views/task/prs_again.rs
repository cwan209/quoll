//! A finished task that was not delivered while no open card is its own: Quoll goes on trying by
//! itself. One card asks for a sign-in on behalf of every task, and the person may have closed it,
//! so "Handle" led to a page with nothing to press.

use captain_client::CallOptions;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::Button;
use gpui_kit::{ClickEvent, Context, SharedString};
use serde_json::json;

use super::prs::{Act, Row, why_failed};
use super::prs_view::PrStrip;
use crate::app::routes::TaskTab;
use crate::app::strip;
use crate::store::model::{Ask, Data};
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::{t, tf};

/// Whether the Work tab of `page` has the card of `ask`: its own and its subtasks'.
pub(super) fn has_card(data: &Data, page: &str, ask: &Ask) -> bool {
    let task = ask.task_id.as_deref();
    task.is_some_and(|t| data.is_under(t, page))
}

/// Where `r`, about work that was not delivered, leads, by whether its card is still open.
pub(super) fn by_its_card(r: &mut Row, data: &Data) {
    let (Act::Handle(task, tab), Some(ask)) = (&mut r.act, &r.ask) else {
        return;
    };
    match data.all_asks().find(|a| a.id == *ask) {
        // The result has any task's card, in its PR block.
        Some(a) if !has_card(data, task, a) => *tab = TaskTab::Result,
        Some(_) => {}
        None => {
            r.act = Act::Again(std::mem::take(task));
            let said = t!("Quoll 会自己再试", "Quoll tries again by itself");
            r.doing = Some((said.to_owned(), Tone::Muted));
        }
    }
}

impl PrStrip {
    pub(super) fn again_button(
        &self,
        id: SharedString,
        task: String,
        cx: &mut Context<Self>,
    ) -> Button {
        let going = self.pressed.again.contains(&task);
        parts::secondary(id, t!("再试一次", "Try again"), cx)
            .disabled(going)
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() == 1 {
                    this.deliver(&task, cx);
                }
            }))
    }

    fn deliver(&mut self, task: &str, cx: &mut Context<Self>) {
        if !self.pressed.again.insert(task.to_owned()) {
            return;
        }
        cx.notify();
        let params = json!({"id": task});
        let store = self.store.read(cx);
        let reply = store.call("task.openPr", &params, &CallOptions::default(), cx);
        let (task, this) = (task.to_owned(), cx.weak_entity());
        // Kept by the app: the person may go to another page meanwhile.
        let sent = cx.spawn(async move |_, cx| {
            let reply = reply.await;
            cx.update(|cx| {
                match reply {
                    Ok(_) => strip::say(t!("PR 开好了", "The PR is open"), cx),
                    Err(e) => {
                        let why = why_failed(&e.body.message);
                        strip::failed(tf!("还是没成：{why}", "Still not delivered: {why}"), cx);
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.pressed.again.remove(&task);
                    this.look(cx);
                    cx.notify();
                });
            });
        });
        strip::send(sent, cx);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::super::prs::{Look, read, rows};
    use super::*;
    use crate::store::model::Node;

    #[test]
    fn the_button_leads_to_where_the_card_is() {
        let node = |id: &str| Node {
            id: id.into(),
            ..Node::default()
        };
        let card = |task: &str| Ask {
            id: "a_1".into(),
            task_id: Some(task.into()),
            ..Ask::default()
        };
        let act = |asks: Vec<Ask>| {
            let data = Data {
                nodes: vec![node("t_1"), node("t_2")],
                loose_asks: asks,
                ..Data::default()
            };
            let failed = json!([{"taskId": "t_1", "askId": "a_1", "step": "open",
                "branch": "b", "reason": "x"}]);
            let prs = read(&json!({"items": [], "failed": failed}));
            let mut r = rows(&prs, "t_1", &|_| None, &Look::default(), 0).remove(0);
            by_its_card(&mut r, &data);
            r.act
        };
        let work = Act::Handle("t_1".into(), TaskTab::Work);
        assert_eq!(act(vec![card("t_1")]), work);
        let result = Act::Handle("t_1".into(), TaskTab::Result);
        assert_eq!(act(vec![card("t_2")]), result);
        assert_eq!(act(vec![]), Act::Again("t_1".into()));
    }
}
