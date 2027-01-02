use super::super::{finding_out, needs, runs, stands};
use super::*;
use crate::store::model::{Ask, Data, Job, Triage, Watched};
use crate::views::asks::card;

fn watched() -> Watched {
    serde_json::from_value(json!({
        "lookout": {"id": "lo_1", "name": "线上事故", "url": "https://x.example", "on": true,
            "lastLookedAt": "2027-01-01T00:00:00Z"},
        "calling": [{"id": "si_1", "key": "#7", "title": "Checkout fails", "state": "called",
            "why": "用户付不了款", "askId": "a_1", "seenAt": "2027-01-01T00:00:00Z"}],
    }))
    .unwrap()
}

fn data(w: Watched) -> Data {
    Data {
        lookouts: vec![w],
        loose_asks: vec![Ask {
            id: "a_1".into(),
            kind: "stuck".into(),
            body: "线上事故: Checkout fails".into(),
            ..Ask::default()
        }],
        loaded: true,
        ..Data::default()
    }
}

fn labels(d: &Data) -> Vec<String> {
    let c = card::card(d, &d.loose_asks[0]);
    c.buttons.into_iter().map(|b| b.label).collect()
}

#[test]
fn a_call_says_what_is_wrong_and_offers_the_job_first() {
    let mut w = watched();
    let plain = data(w.clone());
    assert_eq!(labels(&plain), ["看详情", "我自己来", "这种不用叫我"]);
    w.calling[0].triage = Some(Triage {
        headline: "每 5 单有 1 单付不了款".into(),
        cause: Some("#482 改了优惠券".into()),
        suggest: Some("先撤回".into()),
        job: Some(Job {
            label: "准备撤回的 PR".into(),
            text: "Revert #482".into(),
        }),
        ..Triage::default()
    });
    let d = data(w);
    assert_eq!(labels(&d)[0], "准备撤回的 PR");
    let c = card::card(&d, &d.loose_asks[0]);
    assert_eq!((c.label, c.title.as_str()), ("出事了", "线上事故"));
    assert_eq!(c.body[1], "多半因为：#482 改了优惠券");
    let Act::Hand { words, done } = &c.buttons[0].act else {
        panic!("{:?}", c.buttons[0]);
    };
    assert!(words.starts_with("新任务，直接跑：\n\n准备撤回的 PR\n\nRevert #482"));
    assert_eq!(done.call.method, "ask.dismiss");
    let (title, body) = note(d.lookout_of("a_1").unwrap());
    assert_eq!(title, "线上事故：每 5 单有 1 单付不了款");
    assert!(body.contains("先撤回"));
}

#[test]
fn a_page_that_wants_a_sign_in_offers_it() {
    let mut w = watched();
    w.calling.clear();
    w.lookout.blind = Some(Blind {
        since: "2027-01-01T00:00:00Z".into(),
        why: "sign_in".into(),
        detail: String::new(),
        ask_id: Some("a_1".into()),
    });
    assert_eq!(needs(&w), Some("看不见了"));
    assert_eq!(labels(&data(w.clone())), ["去登录", "先关掉"]);
    if let Some(b) = &mut w.lookout.blind {
        b.why = "not_reached".into();
    }
    assert_eq!(labels(&data(w.clone()))[0], "知道了");
    w.lookout.on = false;
    assert_eq!((needs(&w), stands(&w, true)), (None, "关着，出事不会叫你"));
}

#[test]
fn a_script_that_failed_says_why_in_its_own_words() {
    let mut w = watched();
    w.calling.clear();
    w.lookout.url = String::new();
    w.lookout.script = Some("/bin/incidents".into());
    w.lookout.blind = Some(Blind {
        since: "2027-01-01T00:00:00Z".into(),
        why: "not_reached".into(),
        detail: "登录过期了，重新登录".into(),
        ask_id: Some("a_1".into()),
    });
    let d = data(w);
    let c = card::card(&d, &d.loose_asks[0]);
    assert!(c.body[1].starts_with("脚本没跑成：登录过期了，重新登录。"));
    assert_eq!(labels(&d), ["知道了", "先关掉"]);
}

#[test]
fn a_job_that_stopped_is_told_from_one_that_failed() {
    let mut l = watched().lookout;
    l.reported = true;
    let blind = |detail: &str| Blind {
        why: "not_reached".into(),
        detail: detail.into(),
        ..Blind::default()
    };
    assert!(blind_words(&l, &blind("")).starts_with("外面的定时任务一直没来报，可能停了。"));
    assert!(blind_words(&l, &blind("登录过期了")).starts_with("外面的定时任务说：登录过期了。"));
}

#[test]
fn a_switch_says_what_it_starts_before_it_is_on() {
    let mut l = watched().lookout;
    l.script = Some("/bin/backups".into());
    l.interval_sec = 600;
    assert_eq!(runs(&l), None);
    l.on = false;
    let said = runs(&l).unwrap();
    assert_eq!(said, "打开后每 10 分钟运行一次 /bin/backups");
}

#[test]
fn what_hits_users_now_stands_over_older_cards() {
    let mut d = data(watched());
    let old = Ask {
        id: "a_0".into(),
        kind: "question".into(),
        body: "哪个价目表？".into(),
        ..Ask::default()
    };
    d.loose_asks.insert(0, old);
    let ids: Vec<_> = card::cards(&d).into_iter().map(|c| c.ask_id).collect();
    assert_eq!(ids, ["a_1", "a_0"]);
}

#[test]
fn it_is_not_all_quiet_while_it_finds_out() {
    let mut w = watched();
    let mut s = w.calling.remove(0);
    assert!(!finding_out(&s));
    s.ask_id = None;
    assert!(finding_out(&s));
    assert_eq!(stands(&w, true), "开着，有件事正在查");
    s.earlier = true;
    assert!(!finding_out(&s));
}
