//! Headless tests of what coming back to the app does: the sidebar takes its order then, and only then.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::here::{self, Here};
use captain_desktop::store::model::{Data, Node};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

fn data(states: [&str; 3]) -> Data {
    let node = |(id, state): (&str, &str)| Node {
        id: format!("t_{id}"),
        title: id.into(),
        display_state: state.into(),
        ..Node::default()
    };
    Data {
        nodes: ["a", "b", "c"].into_iter().zip(states).map(node).collect(),
        loaded: true,
        connected: true,
        ..Data::default()
    }
}

fn order(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<&'static str> {
    app.window(cx, |w, _| {
        let mut ids = ["task-t_a", "task-t_b", "task-t_c"];
        let top = |id: &'static str| f32::from(w.find(id).bounds().top());
        ids.sort_by(|a, b| top(a).total_cmp(&top(b)));
        ids.to_vec()
    })
}

#[gpui_kit::test]
fn the_tasks_take_their_order_when_the_person_comes_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = here::path(dir.path());
    std::fs::write(&file, r#"{"last": 1000}"#).unwrap();
    cx.update(|cx| cx.set_global(Here::at(file.clone())));
    let app = support::open(cx, data(["todo", "running", "running"]));
    assert_eq!(order(&app, cx), ["task-t_b", "task-t_c", "task-t_a"]);

    // A task that fails meanwhile keeps its row under the person's eyes.
    app.set_data(cx, data(["todo", "running", "failed"]));
    assert_eq!(order(&app, cx), ["task-t_b", "task-t_c", "task-t_a"]);
    let now = jiff::Timestamp::now().as_second();
    cx.update(|cx| here::is_here_at(now + 300, cx));
    cx.run_until_parked();
    assert_eq!(order(&app, cx), ["task-t_b", "task-t_c", "task-t_a"]);

    // Back after more than ten minutes.
    cx.update(|cx| here::is_here_at(now + 2000, cx));
    cx.run_until_parked();
    assert_eq!(order(&app, cx), ["task-t_c", "task-t_b", "task-t_a"]);
    cx.update(|cx| here::acts_at(now + 2007, cx));
    let noted = std::fs::read_to_string(dir.path().join("desktop-returns.jsonl")).unwrap();
    assert!(noted.contains("\"firstActAfter\":7"), "{noted}");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains(&(now + 2000).to_string())
    );
}
