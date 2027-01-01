use std::fs::{File, create_dir_all};
use std::time::Duration;

use super::*;
use crate::store::model::Node;

/// A picture of that size, taken `minute` minutes in: its header is all that is read.
fn take(dir: &Path, run: &str, name: &str, (w, h): (u32, u32), minute: u64) {
    let dir = dir.join("artifacts/browser").join(run);
    create_dir_all(&dir).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(w.to_be_bytes());
    png.extend(h.to_be_bytes());
    png.extend([8, 6, 0, 0, 0]);
    let file = dir.join(name);
    std::fs::write(&file, png).unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(minute * 60);
    let file = File::options().write(true).open(file).unwrap();
    file.set_modified(at).unwrap();
}

fn took(task: &str, runs: &[&str]) -> Took {
    Took {
        task: task.into(),
        runs: runs.iter().map(|r| (*r).to_owned()).collect(),
        since: None,
    }
}

fn names(s: &Shots) -> [Option<&str>; 2] {
    [&s.desktop, &s.phone].map(|s| s.as_ref()?.file.file_name()?.to_str())
}

#[test]
fn the_top_of_the_page_as_it_was_last_at_each_width() {
    let home = tempfile::tempdir().unwrap();
    let take = |run, name, size, at| take(home.path(), &format!("shots/{run}"), name, size, at);
    let runs = [took("t", &["r_1", "r_2", "r_none"])];
    assert_eq!(read(home.path(), &runs), Shots::default());

    take("r_1", "t1-2026-12-25T10-00-00-000Z.png", (1280, 800), 9);
    let shots = read(home.path(), &runs);
    assert_eq!(
        names(&shots),
        [Some("t1-2026-12-25T10-00-00-000Z.png"), None]
    );

    take("r_1", "t2-1280x900-1-old.png", (1280, 900), 2);
    take("r_2", "t3-1280x900-1-new.png", (1280, 900), 5);
    take("r_2", "t3-1280x900-2-new.png", (1280, 900), 6);
    take("r_2", "t3-390x844-1-new.png", (390, 844), 5);
    take("r_other", "t4-1280x900-1-x.png", (1280, 900), 8);
    take("r_2", "notes.txt", (1, 1), 9);
    let shots = read(home.path(), &runs);
    let want = [Some("t3-1280x900-1-new.png"), Some("t3-390x844-1-new.png")];
    assert_eq!(names(&shots), want);
}

#[test]
fn a_broken_picture_is_left_out() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("artifacts/browser/shots/r_1");
    create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t-1280x900-1-x.png"), "no picture").unwrap();
    assert_eq!(read(home.path(), &[took("t", &["r_1"])]), Shots::default());
}

#[test]
fn drawings_of_the_plan_are_no_result() {
    let list = json!({"items": [
        {"id": "r_w", "role": "worker"},
        {"id": "r_l", "role": "leader"},
        {"id": "r_v", "role": "verifier", "purpose": null},
        {"id": "r_p", "role": "verifier", "purpose": "plan_check"},
        {"id": "../r", "role": "worker"}]});
    assert_eq!(runs(&list), ["r_w", "r_v"]);
    assert!(runs(&Value::Null).is_empty());
}

#[test]
fn a_task_and_all_below_it() {
    let node = |id: &str, up: Option<&str>| Node {
        id: id.into(),
        parent_id: up.map(Into::into),
        ..Node::default()
    };
    let data = Data {
        nodes: vec![
            node("a", None),
            node("b", Some("a")),
            node("c", Some("b")),
            node("d", None),
        ],
        ..Data::default()
    };
    assert_eq!(tasks(&data, "a"), ["a", "b", "c"]);
    assert_eq!(tasks(&data, "c"), ["c"]);
}

/// The page a task printed was kept as proof, and a later look at another page was shown (round 63).
#[test]
fn what_an_agent_kept_comes_before_what_it_looked_at() {
    let home = tempfile::tempdir().unwrap();
    let take = |dir, name, size, at| take(home.path(), dir, name, size, at);
    let tasks = [took("t_a", &["r_1"]), took("t_b", &[]), took("t_none", &[])];
    take("shots/r_1", "t3-1280x900-1-new.png", (1280, 900), 20);
    take("t_a", "b-page.png", (1280, 713), 5);
    take("t_b", "b-before.png", (1280, 713), 6);
    take("t_b", "b-print.png", (718, 1047), 11);
    take("t_b", "b-long.png", (718, 1047), 12);
    let shots = read(home.path(), &tasks);
    let names = |s: &Shots| -> Vec<String> {
        let name = |s: &Shot| s.file.file_name().unwrap().to_string_lossy().into_owned();
        s.kept.iter().map(name).collect()
    };
    assert_eq!(names(&shots), ["b-print.png", "b-long.png"]);
    assert!(shots.desktop.is_none());

    // No more than can be read side by side, the last ones.
    for (name, at) in [("b-1.png", 13), ("b-2.png", 13), ("b-3.png", 14)] {
        take("t_b", name, (1280, 713), at);
    }
    assert_eq!(names(&read(home.path(), &tasks)).len(), 2);
}

/// The person said that a voucher never expires, and the page went on showing its last day (round 65).
#[test]
fn a_picture_of_what_was_asked_for_before_is_not_shown() {
    let home = tempfile::tempdir().unwrap();
    let take = |dir, name, at| take(home.path(), dir, name, (1280, 900), at);
    take("t_a", "b-old.png", 44);
    take("shots/r_1", "t1-1280x900-1-old.png", 45);
    let minute = |m: u64| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(m * 60));
    let at = |since| {
        let t = Took {
            since,
            ..took("t_a", &["r_1"])
        };
        read(home.path(), &[t])
    };
    assert_eq!(at(minute(30)).kept.len(), 1);
    assert_eq!(at(minute(52)), Shots::default());
    take("shots/r_1", "t2-1280x900-1-new.png", 53);
    let now = at(minute(52));
    assert!(now.kept.is_empty());
    assert_eq!(names(&now), [Some("t2-1280x900-1-new.png"), None]);
}

#[test]
fn only_a_change_that_was_worked_in_makes_pictures_old() {
    let item = |minute: u32, text: &str| Item {
        kind: "task.updated".into(),
        ts: format!("1970-01-01T00:{minute:02}:00.000Z"),
        text: text.into(),
        ..Item::default()
    };
    let at = |items: &[Item]| {
        let at = asked_anew(items)?.duration_since(SystemTime::UNIX_EPOCH);
        Some(at.unwrap().as_secs() / 60)
    };
    let mut items = vec![
        item(1, "intent: todo → verify"),
        item(2, "title: a → brief: b"),
    ];
    assert_eq!(at(&items), None);
    items.push(item(3, "brief: x → y; acceptance: 1 → 2"));
    assert_eq!(at(&items), Some(3));
    items.push(item(4, "intent: verify → done"));
    items.push(item(5, "acceptance: 2 → 3"));
    assert_eq!(at(&items), Some(3), "nobody worked on it since");
    items.push(item(6, "intent: done → todo"));
    assert_eq!(at(&items), Some(5));
}
