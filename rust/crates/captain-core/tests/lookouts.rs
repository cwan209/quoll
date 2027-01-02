#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Lookouts: what was seen is one row per thing, a replay rebuilds it, and a removed one is gone from
//! the log too.

use captain_core::domains::lookouts::{
    AddParams, Blind, BlindWhy, GetParams, LookoutRef, PageSeen, Seen, SetParams, SightingState,
    Taught, TeachParams,
};
use captain_core::{Core, Ctx, ReadEventsParams};
use captain_protocol::ErrorCode;

fn by(actor: &str) -> Ctx {
    Ctx::new(actor, "2027-01-01T02:00:00.000Z")
}

fn added(c: &mut Core) -> String {
    let p = AddParams {
        name: " Incidents ".into(),
        asked: "Watch the incident page".into(),
        url: "https://status.example.com".into(),
        script: None,
        reported: false,
        call_when: "customers cannot pay".into(),
        then: None,
        repo: None,
        interval_sec: None,
        off: false,
    };
    c.lookout_add(&by("user"), &p).unwrap().result.lookout.id
}

fn seen(key: &str, state: SightingState) -> Seen {
    Seen {
        key: key.into(),
        title: format!("{key} payment API slow"),
        url: None,
        state,
        why: "private words".into(),
        judge_again_at: None,
        over_at: None,
        triage: None,
        ask_id: None,
        task_id: None,
        earlier: false,
    }
}

fn get(c: &Core, id: &str) -> captain_core::domains::lookouts::WithSightings {
    let p = GetParams {
        id: id.into(),
        limit: None,
    };
    c.lookout_get(&p).unwrap()
}

fn set(id: &str) -> SetParams {
    SetParams {
        id: id.into(),
        ..SetParams::default()
    }
}

fn replays(c: &Core) {
    assert_eq!(c.check_state().unwrap().replay, Vec::<String>::new());
}

#[test]
fn the_same_key_is_the_same_thing_and_a_replay_rebuilds_it() {
    let mut c = Core::open_in_memory().unwrap();
    let id = added(&mut c);
    let l = get(&c, &id).lookout;
    assert_eq!((l.name.as_str(), l.interval_sec), ("Incidents", 300));
    assert!(l.on);
    let first = [seen("#1", SightingState::Waiting)];
    let made = c.lookout_saw(&by("system"), &id, &first).unwrap().result;
    let p = TeachParams {
        sighting: made[0].id.clone(),
        taught: Taught::Quiet,
    };
    c.lookout_teach(&by("user"), &p).unwrap();
    let next = [
        seen("#1", SightingState::Called),
        seen("#2", SightingState::Quiet),
    ];
    c.lookout_saw(&by("system"), &id, &next).unwrap();
    let all = get(&c, &id).sightings;
    assert_eq!(all.len(), 2);
    let one = all.iter().find(|s| s.seen.key == "#1").unwrap();
    assert_eq!(one.id, made[0].id);
    assert_eq!(one.seen.state, SightingState::Called);
    assert_eq!(one.taught, Some(Taught::Quiet), "what was taught stays");

    let events = |c: &Core| c.read_events(&ReadEventsParams::default()).unwrap().len();
    let before = events(&c);
    c.lookout_saw(&by("system"), &id, &next).unwrap();
    assert_eq!(events(&c), before, "nothing new writes nothing");

    let over = Seen {
        over_at: Some("2027-01-01T03:00:00.000Z".into()),
        ..seen("#2", SightingState::Quiet)
    };
    c.lookout_saw(&by("system"), &id, &[over]).unwrap();
    assert_eq!(get(&c, &id).sightings.len(), 2);
    c.lookout_saw(&by("system"), &id, &next[1..]).unwrap();
    let all = get(&c, &id).sightings;
    assert_eq!(all.len(), 3, "the same thing again is another one");
    replays(&c);
}

#[test]
fn another_page_forgets_what_was_read_on_the_old_one() {
    let mut c = Core::open_in_memory().unwrap();
    let id = added(&mut c);
    let page = PageSeen {
        looked_at: Some("2027-01-01T02:00:00.000Z".into()),
        lines: vec!["All good".into()],
        ..PageSeen::default()
    };
    c.lookout_page_put(&by("system"), &id, &page).unwrap();
    let blind = Blind {
        since: "2027-01-01T02:00:00.000Z".into(),
        why: BlindWhy::SignIn,
        detail: "it asks for a password".into(),
        ask_id: None,
    };
    c.lookout_blind(&by("system"), &id, Some(&blind)).unwrap();
    assert_eq!(c.lookout_page(&id).unwrap(), page);
    let l = get(&c, &id).lookout;
    assert_eq!(
        (l.last_looked_at, l.blind),
        (page.looked_at.clone(), Some(blind))
    );

    let moved = SetParams {
        url: Some("https://status.example.org".into()),
        ..set(&id)
    };
    c.lookout_set(&by("user"), &moved).unwrap();
    assert_eq!(c.lookout_page(&id).unwrap(), PageSeen::default());
    assert_eq!(get(&c, &id).lookout.blind, None);

    c.lookout_page_put(&by("system"), &id, &page).unwrap();
    let off = SetParams {
        on: Some(false),
        ..set(&id)
    };
    assert!(!c.lookout_set(&by("user"), &off).unwrap().result.lookout.on);
    assert_eq!(c.lookout_page(&id).unwrap(), PageSeen::default());
    replays(&c);
}

#[test]
fn the_last_report_outlives_a_change_and_goes_with_its_lookout() {
    let mut c = Core::open_in_memory().unwrap();
    let id = added(&mut c);
    assert_eq!(c.lookout_last_report(&id).unwrap(), None);
    for said in [Ok("#1 Pay fails".to_owned()), Err("signed out".to_owned())] {
        c.lookout_report(&by("user"), &id, &said).unwrap();
        assert_eq!(c.lookout_last_report(&id).unwrap().unwrap().said, said);
    }
    let off = SetParams {
        on: Some(false),
        ..set(&id)
    };
    c.lookout_set(&by("user"), &off).unwrap();
    assert!(c.lookout_last_report(&id).unwrap().is_some());
    replays(&c);
    let gone = LookoutRef { id: id.clone() };
    c.lookout_remove(&by("user"), &gone).unwrap();
    assert_eq!(c.lookout_last_report(&id).unwrap(), None);
}

#[test]
fn a_removed_one_leaves_nothing_behind() {
    let mut c = Core::open_in_memory().unwrap();
    let id = added(&mut c);
    let one = [seen("#1", SightingState::Quiet)];
    c.lookout_saw(&by("system"), &id, &one).unwrap();
    let p = LookoutRef { id: id.clone() };
    c.lookout_remove(&by("user"), &p).unwrap();
    assert_eq!(c.lookout_list().unwrap().items.len(), 0);
    let gone = c.lookout_remove(&by("user"), &p).unwrap_err();
    assert_eq!(gone.code(), ErrorCode::NotFound);
    // A look that was under way when it was removed.
    c.lookout_page_put(&by("system"), &id, &PageSeen::default())
        .unwrap();
    let log = serde_json::to_string(&c.read_events(&ReadEventsParams::default()).unwrap()).unwrap();
    assert!(!log.contains("private words"));
    replays(&c);
}
