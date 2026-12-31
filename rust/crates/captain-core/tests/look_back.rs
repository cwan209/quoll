#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Finding a place in the old chat: some words, a day, and the chat from there on.

use captain_core::domains::captain::AddMessageParams;
use captain_core::domains::runs::CreateRunParams;
use captain_core::{CaptainFindParams, CaptainFound, CaptainSinceParams, Core, Ctx};
use serde_json::json;

fn say(
    core: &mut Core,
    run: &str,
    at: &str,
    turn: &str,
    origin: &str,
    kind: &str,
    body: &str,
) -> String {
    let p: AddMessageParams = serde_json::from_value(json!({
        "runId": run, "turnId": turn, "origin": origin, "kind": kind, "body": body,
    }))
    .unwrap();
    let ctx = Ctx::new("daemon", at.to_owned());
    core.captain_add_message(&ctx, &p)
        .unwrap()
        .result
        .message
        .id
}

fn bodies(found: &CaptainFound) -> Vec<&str> {
    found.items.iter().map(|m| m.body.as_str()).collect()
}

fn find(core: &Core, text: &str) -> CaptainFound {
    let text = text.to_owned();
    core.captain_find(&CaptainFindParams { text }).unwrap()
}

/// Two days of talk, noon in UTC, so on two days in the time zones people live in.
fn chat() -> (Core, Vec<String>) {
    let mut core = Core::open_in_memory().unwrap();
    let run: CreateRunParams = serde_json::from_value(
        json!({"role": "captain", "adapter": "claude-code", "model": "opus",
        "runToken": "k0123456789012345678901234567890123456789", "logPath": "/l", "cwd": "/w"}),
    )
    .unwrap();
    let ctx = Ctx::new("captain", "2026-12-27T11:00:00.000Z".to_owned());
    let run = core.run_create(&ctx, &run).unwrap().result.run.run.id;
    let (a, b) = ("2026-12-27T12:00:00.000Z", "2026-12-28T12:00:00.000Z");
    let rows = [
        (
            a,
            "t1",
            "user",
            "user_text",
            "Export does nothing in Safari",
        ),
        (a, "t1", "user", "tool_call", "Bash: grep -r Safari"),
        (a, "t1", "user", "assistant_text", "Fixed."),
        (b, "t2", "agent", "user_text", "Task 100% done"),
        (b, "t3", "user", "user_text", "短信登录呢"),
        (b, "t2", "agent", "assistant_text", "safari works again\nok"),
        (b, "t3", "user", "assistant_text", "先不改"),
    ];
    let ids = rows.map(|(at, t, o, k, body)| say(&mut core, &run, at, t, o, k, body));
    (core, ids.to_vec())
}

#[test]
fn a_search_brings_whole_turns_and_what_the_person_wrote_meanwhile() {
    let (core, _) = chat();
    assert_eq!(
        bodies(&find(&core, " safari ")),
        [
            "Export does nothing in Safari",
            "Fixed.",
            "Task 100% done",
            "短信登录呢",
            "safari works again\nok"
        ]
    );
    assert_eq!(bodies(&find(&core, "短信")), ["短信登录呢", "先不改"]);
    // Neither what an agent wrote to Quoll nor a sign that means "anything" to the database.
    assert!(find(&core, "100%").items.is_empty());
    assert!(find(&core, "s_fari").items.is_empty());
    let empty = CaptainFindParams { text: " ".into() };
    assert!(core.captain_find(&empty).is_err());
}

#[test]
fn days_name_the_first_message_and_the_chat_reads_on_from_it() {
    let (core, ids) = chat();
    let days = core.captain_days().unwrap().items;
    let first: Vec<_> = days.iter().map(|d| d.id.clone()).collect();
    assert_eq!(first, [ids[0].clone(), ids[4].clone()]);
    assert!(days[0].day < days[1].day && days[0].day.len() == 10);

    let since = |id: &str, limit| {
        let p = CaptainSinceParams {
            id: id.to_owned(),
            limit: Some(limit),
        };
        core.captain_since(&p)
    };
    let page = since(&ids[4], 2).unwrap();
    assert_eq!(bodies(&page), ["短信登录呢", "safari works again\nok"]);
    assert!(page.more);
    assert!(!since(&ids[4], 3).unwrap().more);
    assert!(since("m_01", 3).is_err());
}
