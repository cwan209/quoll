use captain_core::domains::captain::AddMessageParams;
use captain_core::{
    Ask, AskKind, AskState, CaptainMessageKind, CreateAskParams, Origin, RunRole, TaskIntent,
    VerdictResult,
};
use serde_json::json;

use super::super::tests::{asks, intent, partial, task, until};
use super::takes;
use crate::domain::CallOptions;
use crate::testkit::{Harness, RunCall, settle};

const TOTAL: &str = "订单列表加总金额";

#[test]
fn only_plain_words_about_this_task_take_it() {
    for (words, title) in [
        ("那张订单总金额的，按现在这样收下就行", TOTAL),
        (
            "早上那张 53 的卡片，就按部分通过算，别再问了",
            "#53 指到 main",
        ),
        ("保持现状，验收按部分通过", "#53 指到 main"),
        ("收下吧", TOTAL),
        ("Accept it as is", "Order total"),
        (
            "ok, just accept the order total as it is, don't ask me again",
            "Order total",
        ),
    ] {
        assert!(takes(words, title, &[]), "{words}");
    }
    for words in [
        "先别收下",
        "不要按现在这样收下",
        "测试过了就收下",
        "收下吗？",
        "现在这样就行",
        "除了总金额都收下",
        "收下，再改一下颜色",
        "收下登录页那张",
        "把 #12 合了，订单总金额收下",
        "金额收下但是要改",
        "Don't accept it as is",
        "accept it as is once the tests pass",
        "accept the login page as is",
        "looks good",
        "take the bus as it is",
    ] {
        assert!(!takes(words, TOTAL, &[]), "{words}");
        assert!(!takes(words, "Order total", &[]), "{words}");
    }
    // Several wait: the words have to tell them apart.
    let others = ["订单总数".to_owned()];
    assert!(takes("金额那张收下", TOTAL, &others));
    assert!(!takes("收下吧", TOTAL, &others));
    assert!(!takes("订单那张收下", TOTAL, &others));
    assert!(!takes("单收下", TOTAL, &[]), "one letter is no name");
}

/// What the person types in the chat.
fn types(h: &Harness, run: &str, body: &str) {
    h.rt.clock.advance(1000);
    let p = AddMessageParams {
        run_id: run.to_owned(),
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

/// The person types `words` after a check that failed, and the chat agent marks the task done.
async fn done_after(words: &[&str]) -> (VerdictResult, String) {
    let h = Harness::new(true).await;
    let id = task(&h).await;
    h.agent(RunRole::Worker, Some(&id));
    let quoll = h.agent(RunRole::Captain, None);
    types(&h, &quoll.run.as_ref().unwrap().id, "收下");
    partial(&h, &id, "lint fails").await;
    for w in words {
        types(&h, &quoll.run.as_ref().unwrap().id, w);
    }
    let v = h.ok("task.get", json!({"id": id})).await["task"]["version"].clone();
    let p = json!({"id": id, "expectVersion": v, "patch": {"intent": "done"}});
    h.call_as(&quoll, "task.update", p, CallOptions::default())
        .await
        .unwrap();
    assert_eq!(intent(&h, &id), TaskIntent::Done);
    let last = h.store.query(|c| c.verdict_list(&id)).unwrap().remove(0);
    (last.result, last.summary)
}

/// "按现在这样收下就行", and a minute later a card said that the task was done without a check.
#[tokio::test]
async fn work_the_person_takes_in_the_chat_has_passed() {
    let (result, summary) = done_after(&["按现在这样收下就行"]).await;
    assert_eq!(result, VerdictResult::Pass);
    assert!(
        summary.starts_with("Accepted as is by the person."),
        "{summary}"
    );
    assert!(summary.ends_with("lint fails"), "{summary}");
}

#[tokio::test]
async fn other_words_leave_the_check_open() {
    let cases: [&[&str]; 4] = [
        // Only the one before the card, about something else.
        &[],
        &["那就这样吧"],
        &["收下", "等一下，先别"],
        &["除了颜色都收下"],
    ];
    for words in cases {
        assert_eq!(
            done_after(words).await.0,
            VerdictResult::Partial,
            "{words:?}"
        );
    }
}

/// A worker's question about the task, as it stands open.
fn question(h: &Harness, id: &str, run: &str) -> Ask {
    let p = CreateAskParams {
        body: "Two more lines are in the diff. Keep them?".into(),
        task_id: Some(id.to_owned()),
        run_id: Some(run.to_owned()),
        kind: Some(AskKind::Question),
        route_to: Some("user".into()),
        ..CreateAskParams::default()
    };
    h.store
        .command_as(&format!("run:{run}"), |c, ctx| c.ask_create(ctx, &p))
        .unwrap()
        .ask
}

/// "保持现状，验收按部分通过" went to the worker, which stopped, and the same was asked on a card.
#[tokio::test]
async fn the_answer_to_the_worker_can_take_the_work() {
    let h = Harness::new(true).await;
    let id = task(&h).await;
    let worker = h.agent(RunRole::Worker, Some(&id)).run.unwrap().id;
    let card = partial(&h, &id, "two lines more").await;
    let answer = |ask: &Ask, text: &str| json!({"id": ask.id, "text": text});

    let ask = question(&h, &id, &worker);
    h.ok("ask.answer", answer(&ask, "先保持现状")).await;
    settle().await;
    assert_eq!(intent(&h, &id), TaskIntent::Todo);

    let ask = question(&h, &id, &worker);
    h.ok("ask.answer", answer(&ask, "保持现状，验收按部分通过"))
        .await;
    until(|| intent(&h, &id) == TaskIntent::Done).await;
    assert_eq!(intent(&h, &id), TaskIntent::Done);
    let told = |c: &RunCall| matches!(c, RunCall::Send(_, t) if t.contains("验收按部分通过"));
    assert!(!h.runs.calls().iter().any(told), "the worker is not woken");
    let left = asks(&h, &id).into_iter().find(|a| a.id == card.id).unwrap();
    until(|| {
        asks(&h, &id)
            .iter()
            .all(|a| a.id != left.id || a.state != AskState::Open)
    })
    .await;
}

/// Nobody but the person: a leader's same words change nothing.
#[tokio::test]
async fn a_leaders_answer_takes_nothing() {
    let h = Harness::new(true).await;
    let id = task(&h).await;
    let worker = h.agent(RunRole::Worker, Some(&id)).run.unwrap().id;
    let leader = h.agent(RunRole::Leader, Some(&id));
    partial(&h, &id, "two lines more").await;
    let ask = question(&h, &id, &worker);
    let to =
        json!({"id": ask.id, "routeTo": format!("leader:{}", leader.run.as_ref().unwrap().id)});
    h.ok("ask.route", to).await;
    let p = json!({"id": ask.id, "text": "验收按部分通过"});
    h.call_as(&leader, "ask.answer", p, CallOptions::default())
        .await
        .unwrap();
    settle().await;
    assert_eq!(intent(&h, &id), TaskIntent::Todo);
}
