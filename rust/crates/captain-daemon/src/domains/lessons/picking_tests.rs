use serde_json::json;

use super::*;
use crate::testkit::{Harness, create};

fn lessons(n: usize) -> Vec<Lesson> {
    (1..=n)
        .map(|n| {
            serde_json::from_value(json!({
                "id": format!("l_{n}"), "repo": "/w", "kind": "fact", "title": format!("t{n}"),
                "body": "b", "evidence": "", "state": "kept", "taskId": "t", "taskTitle": "T",
                "createdAt": "a", "updatedAt": "a"
            }))
            .unwrap()
        })
        .collect()
}

#[test]
fn what_fits_comes_first_and_each_list_has_an_end() {
    let of = |answer: &str| picked(answer, &lessons(9));
    let some = |ids: &[&str]| Some(ids.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert_eq!(
        of(r#"Here: {"every": [1, 2], "fits": [4, 1]}"#),
        some(&["l_4", "l_1", "l_2"])
    );
    assert_eq!(
        of(r#"{"every": [1,2,3,4], "fits": [5,6,7,8]}"#),
        some(&["l_5", "l_6", "l_7", "l_1", "l_2", "l_3"])
    );
    assert_eq!(of(r#"{"every": [], "fits": []}"#), some(&[]));
    for broken in [
        "none",
        r#"{"lessons": []}"#,
        r#"{"fits": [0]}"#,
        r#"{"fits": [10]}"#,
    ] {
        assert_eq!(of(broken), None, "{broken}");
    }
}

/// A `claude` that answers `picked` after `seconds`, and adds each question to the file `asked` in `dir`.
fn model(dir: &std::path::Path, picked: &str, seconds: &str) -> std::path::PathBuf {
    let claude = dir.join("claude");
    let printed = json!({ "is_error": false, "result": picked, "total_cost_usd": 0.001 });
    let script = format!(
        "#!/bin/sh\ncat >>{}/asked\nsleep {seconds}\necho '{printed}'\n",
        dir.display()
    );
    crate::testkit::script(&claude, &script);
    claude
}

#[tokio::test]
async fn one_that_is_asked_already_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let claude = model(dir.path(), r#"{"every": [], "fits": [2]}"#, "0.3");
    let path = std::env::var("PATH").unwrap();
    let h = Harness::with_vars(&[
        ("CAPTAIN_CLAUDE_PATH", claude.to_str().unwrap()),
        ("PATH", &path),
    ])
    .await;
    std::fs::create_dir_all(&h.rt.config.home).unwrap();
    let times = || {
        let asked = std::fs::read_to_string(dir.path().join("asked")).unwrap();
        asked.matches("# The task\n").count()
    };
    let mut task = create(&h.store, json!({ "title": "t1", "brief": "b" }));
    let (ahead, start) = tokio::join!(
        pick(&h.rt, &task, lessons(3)),
        pick(&h.rt, &task, lessons(3))
    );
    assert_eq!((ahead, start), (vec!["l_2".into()], vec!["l_2".into()]));
    assert_eq!(pick(&h.rt, &task, lessons(3)).await, ["l_2"]);
    assert_eq!(times(), 1);
    task.brief = "another".into();
    pick(&h.rt, &task, lessons(3)).await;
    assert_eq!(times(), 2);
}

#[tokio::test]
async fn a_model_that_finds_nothing_is_believed() {
    let dir = tempfile::tempdir().unwrap();
    let claude = model(dir.path(), r#"{"every": [], "fits": []}"#, "0");
    let path = std::env::var("PATH").unwrap();
    let h = Harness::with_vars(&[
        ("CAPTAIN_CLAUDE_PATH", claude.to_str().unwrap()),
        ("PATH", &path),
    ])
    .await;
    std::fs::create_dir_all(&h.rt.config.home).unwrap();
    let task = create(&h.store, json!({ "title": "t1 and t2", "brief": "b" }));
    assert!(pick(&h.rt, &task, lessons(3)).await.is_empty());
    let asked = std::fs::read_to_string(dir.path().join("asked")).unwrap();
    assert!(asked.contains("# The task\nt1 and t2") && asked.contains("3. t3: b"));
}
