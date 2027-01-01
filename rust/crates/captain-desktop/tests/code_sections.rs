//! The code tab's page by subtask: whose change is where, and where a comment on it goes.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use captain_desktop::app::routes::{Route, TaskTab};
use captain_desktop::store::model::{Node, Verdict};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

fn patch(path: &str, new: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,2 +1,2 @@\n keep\n-old\n+{new}\n"
    )
}

/// The main task's diff, and those of its two subtasks, which both changed `src/a.rs`.
fn diff(p: &Value) -> Value {
    let task = p["taskId"].as_str().unwrap();
    let file = |path: &str, tasks: Value| {
        json!({"path": path, "oldPath": null, "status": "modified", "additions": 1,
            "deletions": 1, "binary": false, "tasks": tasks})
    };
    let files = match task {
        "t_1" => json!([file("src/a.rs", json!([]))]),
        "t_2" => json!([file("src/a.rs", json!([])), file("src/b.rs", json!([]))]),
        _ => json!([
            file("src/a.rs", json!(["t_1", "t_2"])),
            file("src/b.rs", json!(["t_2"])),
            file("notes.txt", json!([]))
        ]),
    };
    json!({"taskId": task, "view": "tree", "base": "x", "head": "y", "truncated": false,
        "note": null, "pending": [], "overlaps": [], "files": files,
        "patch": p["path"].as_str().map(|path| patch(path, task))})
}

fn open(cx: &mut TestAppContext) -> support::TestApp {
    open_with(cx, diff)
}

fn open_with(cx: &mut TestAppContext, diff: fn(&Value) -> Value) -> support::TestApp {
    let mut data = support::sample();
    let node = |id: &str, parent: Option<&str>, title: &str| Node {
        id: id.into(),
        title: title.into(),
        parent_id: parent.map(Into::into),
        display_state: "done".into(),
        ..Node::default()
    };
    data.nodes = vec![
        node("t", None, "登录保持 7 天"),
        node("t_1", Some("t"), "记住登录"),
        node("t_2", Some("t"), "登录页加勾选"),
    ];
    data.nodes[2].verdict = Some(Verdict {
        stage: "verifier".into(),
        result: "pass".into(),
        ..Verdict::default()
    });
    let app = support::open(cx, data);
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, params| {
                Ok(match method {
                    "code.diff" => support::code_diff(params, diff),
                    "verdict.list" => json!({"items": [{"verifierRunId": "r_9"}]}),
                    "verdict.checks" => json!({"commands": [
                        {"command": "pnpm lint", "state": "passed"},
                        {"command": "pnpm test", "state": "passed"}]}),
                    "comment.list" => json!({"threads": []}),
                    "comment.review" => {
                        json!({"threads": [], "to": "agent", "runId": "r_1", "reopened": false})
                    }
                    "task.prs" => json!({"failed": [], "items": [{"taskId": "t_1",
                        "url": "https://github.com/o/r/pull/214", "key": "o/r#214", "title": "x",
                        "doing": {"state": "none"}, "status": {"state": "MERGED", "draft": false,
                            "checks": "SUCCESS", "review": null, "mergeable": "MERGEABLE",
                            "headSha": "a"}}]}),
                    "task.result" => json!({"reply": null, "subtasks": [{"taskId": "t_1",
                        "role": "worker", "model": "opus", "text": "勾了就保持 7 天。还有别的。",
                        "textCut": false, "at": "2026-12-31T00:00:00Z"}]}),
                    _ => json!({}),
                })
            });
        });
    });
    let (id, tab) = ("t".into(), TaskTab::Code);
    app.go(cx, Route::Task { id, tab });
    app.window(cx, |_, _| ());
    app
}

fn rows(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<String> {
    app.window(cx, |w, _| {
        (0..9usize)
            .map_while(|i| Some(w.try_find(("code-row", i))?.label()?.to_owned()))
            .collect()
    })
}

#[gpui_kit::test]
fn each_subtask_has_its_own_files_its_pr_and_what_it_did(cx: &mut TestAppContext) {
    let app = open(cx);
    assert_eq!(
        rows(&app, cx),
        ["M src/a.rs", "M src/a.rs", "M src/b.rs", "M notes.txt"]
    );
    app.window(cx, |w, _| {
        assert_eq!(w.find("code-section-t_1").label(), Some("记住登录"));
        assert_eq!(w.find("code-pr-t_1").label(), Some("#214"));
        assert!(w.try_find("code-pr-t_2").is_none());
        assert_eq!(w.find("code-said-t_1").label(), Some("勾了就保持 7 天"));
        let at = |id: &'static str| w.find(id).bounds().top();
        assert!(at("code-section-t_1") < at("code-file-t_1/src/a.rs"));
        assert!(at("code-file-t_1/src/a.rs") < at("code-section-t_2"));
        assert!(at("code-section-t_2") < at("code-file-t_2/src/a.rs"));
        assert!(at("code-file-t_2/src/b.rs") < at("code-section-t"));
        assert_eq!(w.find(("code-row", 0usize)).selected(), Some(true));
        assert_eq!(w.find(("code-row", 1usize)).selected(), Some(false));
    });
    // The same file under the other subtask is another place.
    app.window(cx, |w, cx| w.click(("code-row", 1usize), cx));
    app.window(cx, |w, _| {
        assert_eq!(w.find(("code-row", 0usize)).selected(), Some(false));
        assert_eq!(w.find(("code-row", 1usize)).selected(), Some(true));
    });
    // The branch did not move: nobody's own change is read twice.
    let read = app.calls(cx);
    let read = read
        .iter()
        .filter(|c| c.params["taskId"] == "t_1" && c.method == "code.diff");
    assert_eq!(read.count(), 1);
}

#[gpui_kit::test]
fn by_folder_each_file_is_there_once(cx: &mut TestAppContext) {
    let app = open(cx);
    app.window(cx, |w, cx| w.click("code-by-folder", cx));
    assert_eq!(rows(&app, cx), ["M src/a.rs", "M src/b.rs", "M notes.txt"]);
    app.window(cx, |w, _| {
        assert!(w.try_find("code-section-t_1").is_none());
        assert!(w.try_find("code-file-t/src/a.rs").is_some());
    });
    app.window(cx, |w, cx| w.click("code-by-task", cx));
    assert_eq!(rows(&app, cx).len(), 4);
}

#[gpui_kit::test]
fn a_section_folds_with_its_files(cx: &mut TestAppContext) {
    let app = open(cx);
    app.window(cx, |w, cx| w.click("code-part-t_1", cx));
    assert_eq!(rows(&app, cx), ["M src/a.rs", "M src/b.rs", "M notes.txt"]);
    // Folded in the list only: the page is for reading on.
    app.window(cx, |w, _| {
        assert!(w.try_find("code-file-t_1/src/a.rs").is_some());
    });
}

/// It goes to the agent that wrote the code, not to the one that leads.
#[gpui_kit::test]
fn a_comment_goes_to_the_subtask_that_made_the_change(cx: &mut TestAppContext) {
    let app = open(cx);
    app.window(cx, |w, cx| {
        let mut file = w.within(("diff-file", 1usize));
        let mut line = file.within(("new", 1usize));
        line.hover("source", cx);
        line.click(("add-annotation", 1usize), cx);
    });
    app.window(cx, |w, cx| {
        w.input("一周太长了", cx);
        w.press("enter", cx);
    });
    app.window(cx, |_, _| ());
    let calls = app.calls(cx);
    let sent = calls.iter().find(|c| c.method == "comment.review");
    let sent = &sent.expect("sent").params;
    assert_eq!(
        sent["id"].as_str().or(sent["taskId"].as_str()),
        Some("t_1"),
        "{sent}"
    );
    assert_eq!(sent["comments"][0]["path"], "src/a.rs");
}

/// A tick folds the file, counts, is there in the list by folder too, and goes once the agent
/// changes the file again.
#[gpui_kit::test]
fn a_ticked_file_folds_until_it_changes_again(cx: &mut TestAppContext) {
    let app = open(cx);
    let count = |cx: &mut TestAppContext| {
        app.window(cx, |w, _| {
            w.find("code-progress").label().map(str::to_owned)
        })
    };
    assert_eq!(count(cx).as_deref(), Some("看过 0 / 4"));
    // Its lines are between its bar and the next section.
    let line = |w: &mut gpui_kit::Window| {
        let bar = w.find("code-file-t_2/src/b.rs").bounds();
        w.find("code-section-t").bounds().top() - bar.bottom() > gpui_kit::px(40.)
    };
    app.window(cx, |w, _| assert!(line(w)));
    app.window(cx, |w, cx| w.click("code-seen-t_2/src/b.rs", cx));
    assert_eq!(count(cx).as_deref(), Some("看过 1 / 4"));
    assert_eq!(rows(&app, cx)[2], "M src/b.rs，看过");
    app.window(cx, |w, _| assert!(!line(w), "folded"));
    // Its row opens it to look something up; it stays ticked.
    app.window(cx, |w, cx| w.click(("code-row", 2usize), cx));
    app.window(cx, |w, _| assert!(line(w)));
    assert_eq!(count(cx).as_deref(), Some("看过 1 / 4"));

    // The agent changes it: the main task's branch moves, and the subtask's own change with it.
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, params| {
                Ok(match method {
                    "code.diff" => support::code_diff(params, |p| {
                        let mut d = diff(p);
                        d["head"] = json!("z");
                        if p["path"] == "src/b.rs" {
                            d["patch"] = json!(patch("src/b.rs", "another"));
                        }
                        d
                    }),
                    _ => json!({}),
                })
            });
        });
    });
    let to = |tab| Route::Task {
        id: "t".into(),
        tab,
    };
    app.go(cx, to(TaskTab::Plan));
    app.go(cx, to(TaskTab::Code));
    assert_eq!(count(cx).as_deref(), Some("看过 0 / 4"));
    app.window(cx, |w, _| {
        assert!(w.try_find("code-stale-t_2/src/b.rs").is_some());
        assert!(w.try_find("code-stale-t_2/src/a.rs").is_none());
        assert!(line(w), "open again");
    });
    app.window(cx, |w, cx| w.click("code-seen-t_2/src/b.rs", cx));
    app.window(cx, |w, _| {
        assert!(w.try_find("code-stale-t_2/src/b.rs").is_none());
    });
}

/// The same with a test and a style sheet in both subtasks.
fn with_boilerplate(p: &Value) -> Value {
    let mut out = diff(p);
    if out["taskId"] != "t" {
        let files = out["files"].as_array_mut().unwrap();
        for path in ["src/a_test.rs", "web/a.css"] {
            let mut file = files[0].clone();
            file["path"] = path.into();
            files.push(file);
        }
    }
    out
}

/// One line for each subtask, which says that the tests passed only where that is known.
#[gpui_kit::test]
fn boilerplate_folds_under_each_subtask(cx: &mut TestAppContext) {
    let app = open_with(cx, with_boilerplate);
    app.window(cx, |_, _| ());
    assert_eq!(
        rows(&app, cx),
        ["M src/a.rs", "M src/a.rs", "M src/b.rs", "M notes.txt"]
    );
    app.window(cx, |w, _| {
        assert_eq!(
            w.find("code-roll-t_1").label(),
            Some("测试 1 个文件，2 行 · 样式 1 个文件，2 行")
        );
        assert_eq!(
            w.find("code-roll-t_2").label(),
            Some("测试 1 个文件，2 行，都通过了 · 样式 1 个文件，2 行")
        );
        assert_eq!(w.find("code-progress").label(), Some("看过 0 / 4"));
        assert_eq!(w.find("code-rolled-t_1").label(), Some("样板 4 行"));
        assert!(w.try_find("code-file-t_1/web/a.css").is_none());
    });
    app.window(cx, |w, cx| w.click("code-rolled-t_1", cx));
    app.window(cx, |w, _| {
        assert!(w.try_find("code-file-t_1/web/a.css").is_some());
        assert!(w.try_find("code-file-t_2/web/a.css").is_none());
    });
}

/// What two agents decided by themselves, the second in a file that would fold away.
fn with_choices(p: &Value) -> Value {
    let mut out = with_boilerplate(p);
    if p["taskId"] == "t" {
        out["choices"] = json!([
            {"taskId": "t_2", "path": "src/b.rs", "line": 9, "text": "keep",
                "what": "勾选框默认勾上", "instead": "默认不勾"},
            {"taskId": "t_1", "path": "src/a_test.rs", "line": 2, "text": "gone",
                "what": "过期不提醒", "instead": ""}]);
    }
    out
}

#[gpui_kit::test]
fn what_the_agents_decided_by_themselves_comes_first(cx: &mut TestAppContext) {
    let app = open_with(cx, with_choices);
    app.window(cx, |_, _| ());
    app.window(cx, |w, _| {
        let at = |id: &'static str| w.find(id).bounds().top();
        assert!(at("code-looks") < at("code-look-1"));
        assert!(at("code-look-2") < at("code-section-t_1"));
        // By section; the line that is gone is not named.
        assert_eq!(
            w.find("code-look-1").label(),
            Some("过期不提醒，在 a_test.rs")
        );
        assert_eq!(
            w.find("code-look-2").label(),
            Some("勾选框默认勾上，在 b.rs:1")
        );
        assert!(w.try_find("code-file-t_1/src/a_test.rs").is_some());
        assert_eq!(w.find("code-look-at-2").label(), Some("勾选框默认勾上"));
        assert!(w.try_find("code-look-at-1").is_none());
        // Neither a file to tick nor one of the rows.
        assert_eq!(w.find("code-progress").label(), Some("看过 0 / 5"));
    });
    app.window(cx, |w, cx| w.click("code-look-2", cx));
    assert_eq!(selected(&app, cx).as_deref(), Some("M src/b.rs"));

    // Opened and left as it was: nobody's words, so no comment waits to be sent.
    app.window(cx, |w, cx| w.click("code-look-change-2", cx));
    app.window(cx, |w, cx| w.press("escape", cx));
    app.window(cx, |w, _| {
        assert!(w.try_find("code-notes-send-all").is_none());
    });

    // The answer to it goes to the agent that decided it, at that line, and is written already.
    app.window(cx, |w, cx| w.click("code-look-change-2", cx));
    app.window(cx, |w, cx| {
        w.input("，别的不动", cx);
        w.press("enter", cx);
    });
    app.window(cx, |_, _| ());
    let calls = app.calls(cx);
    let sent = calls.iter().find(|c| c.method == "comment.review");
    let sent = &sent.expect("sent").params;
    assert_eq!(
        sent["id"].as_str().or(sent["taskId"].as_str()),
        Some("t_2"),
        "{sent}"
    );
    assert_eq!(sent["comments"][0]["path"], "src/b.rs");
    assert_eq!(sent["comments"][0]["body"], "改成：默认不勾，别的不动");

    // By folder they are there too.
    app.window(cx, |w, cx| w.click("code-by-folder", cx));
    app.window(cx, |w, _| {
        let label = w.find("code-look-at-1").label().map(str::to_owned);
        assert_eq!(
            label.as_deref(),
            Some("勾选框默认勾上"),
            "a file of its own there"
        );
    });
}

/// The same with many files before the one the choice is in.
fn with_many(p: &Value) -> Value {
    let mut out = with_choices(p);
    if out["taskId"] == "t_1" {
        let files = out["files"].as_array_mut().unwrap();
        for n in 0..80 {
            let mut file = files[0].clone();
            file["path"] = format!("src/more_{n}.rs").into();
            files.push(file);
        }
    }
    out
}

#[gpui_kit::test]
fn the_list_goes_along_to_the_file_gone_to(cx: &mut TestAppContext) {
    let app = open_with(cx, with_many);
    app.window(cx, |_, _| ());
    let in_sight = |cx: &mut TestAppContext| {
        app.window(cx, |w, _| {
            let list = w.find("code-files").bounds();
            let row = (0..120usize)
                .filter_map(|i| w.try_find(("code-row", i)))
                .find(|r| r.selected() == Some(true));
            let row = row.expect("a marked row");
            (
                row.label().map(str::to_owned),
                row.bounds().bottom() <= list.bottom(),
            )
        })
    };
    app.window(cx, |w, cx| w.click("code-look-2", cx));
    app.window(cx, |_, _| ());
    assert_eq!(in_sight(cx), (Some("M src/b.rs".into()), true));
}

fn selected(app: &support::TestApp, cx: &mut TestAppContext) -> Option<String> {
    app.window(cx, |w, _| {
        (0..9usize)
            .filter_map(|i| w.try_find(("code-row", i)))
            .find(|r| r.selected() == Some(true))
            .and_then(|r| r.label().map(str::to_owned))
    })
}
