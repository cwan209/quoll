use super::*;

fn watched() -> Watched {
    serde_json::from_value(json!({
        "lookout": {"id": "lo_1", "name": "线上事故", "url": "https://x.example", "on": true,
            "lastLookedAt": "2027-01-01T00:00:00Z"},
        "calling": [{"id": "si_1", "key": "#7", "title": "Checkout fails", "state": "called",
            "why": "用户付不了款", "askId": "a_1", "seenAt": "2027-01-01T00:00:00Z"}],
    }))
    .unwrap()
}

#[test]
fn the_week_counts_what_was_new_since_it_is_on() {
    let now = unix_seconds("2027-01-08T12:00:00Z").unwrap();
    let s = |at: &str, state: &str, earlier| Sighting {
        seen_at: at.into(),
        state: state.into(),
        earlier,
        ask_id: Some("a_1".into()),
        ..Sighting::default()
    };
    let mut all = Shown::default();
    assert_eq!(week(&all, now), "这 7 天没有新的事");
    all.sightings = vec![
        s("2027-01-08T11:00:00Z", "quiet", false),
        s("2027-01-07T11:00:00Z", "called", false),
        s("2027-01-07T11:00:00Z", "called", true),
        s("2026-12-20T11:00:00Z", "called", false),
    ];
    assert_eq!(week(&all, now), "这 7 天 2 件，叫了你 1 次");
    // Its card is not there yet.
    all.sightings[1].ask_id = None;
    assert_eq!(week(&all, now), "这 7 天 2 件，没叫过你");
    assert_eq!(outcome(&all.sightings[1]), "正在查");
}

#[test]
fn a_time_is_named_by_its_day() {
    let now = 1_798_800_000;
    let said = |days: i64| day_and_time(now - days * 86_400, now);
    assert!(said(0).starts_with("今天 "));
    assert!(said(1).starts_with("昨天 "));
    assert!(said(3).starts_with('周'), "{}", said(3));
    assert!(said(9).contains('月'));
}

#[test]
fn teaching_turns_it_round_once() {
    let mut s = watched().calling.remove(0);
    let (label, call) = teach(&s).unwrap();
    assert_eq!(label, "这种不用叫我");
    assert_eq!(call.params, json!({"sighting": "si_1", "as": "quiet"}));
    s.taught = Some("quiet".into());
    assert_eq!((teach(&s), taught(&s)), (None, Some("以后不叫你")));
}
