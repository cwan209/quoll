//! Headless tests of the artifacts page.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::routes::Route;
use captain_desktop::ui::open_path::OpenWith;
use captain_desktop::ui::tone::Tone;
use gpui_kit::base::test_support::texts;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, TestAppContext, point, px};
use serde_json::{Value, json};

fn art(n: u8, task: &str, kind: &str, r: &str, title: &str) -> Value {
    json!({"id": format!("af_{n:032x}"), "taskId": task, "kind": kind, "ref": r, "title": title,
        "state": "final", "createdBy": "captain", "createdAt": format!("2026-12-2{n}T00:00:00Z")})
}

fn open(cx: &mut TestAppContext, items: Vec<Value>) -> support::TestApp {
    let app = support::open(cx, support::sample());
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "artifact.list" => json!({"items": items}),
                    "wiki.list" => json!({"items": []}),
                    _ => json!({}),
                })
            });
        });
    });
    app.go(cx, Route::Artifacts);
    app
}

#[gpui_kit::test]
fn the_outputs_shelf_leaves_wiki_pages_to_the_knowledge_shelf(cx: &mut TestAppContext) {
    let app = open(
        cx,
        vec![
            art(
                1,
                "t_a",
                "pr",
                "https://github.com/o/r/pull/7",
                "加重试的 PR",
            ),
            art(2, "t_b", "wiki", "w_1", "测试约定"),
        ],
    );
    app.window(cx, |w, _| {
        assert_eq!(w.find(("output-row", 0usize)).label(), Some("加重试的 PR"));
        assert!(w.try_find(("output-row", 1usize)).is_none());
        assert_eq!(w.find("output-task").label(), Some("加重试"));
    });
    // The other shelf is one click away, and back.
    app.window(cx, |w, cx| support::click_label(w, "知识", cx));
    assert_eq!(app.route(cx), Route::Wiki { slug: None });
    app.window(cx, |w, cx| support::click_label(w, "成品", cx));
    assert_eq!(app.route(cx), Route::Artifacts);
    app.window(cx, |w, cx| w.click("output-task", cx));
    assert_eq!(app.route(cx), Route::task("t_a"));
}

#[gpui_kit::test]
fn a_file_is_read_in_place_and_a_missing_one_says_so(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join("week.md");
    std::fs::write(&there, "这周合了 31 个 PR").unwrap();
    let gone = dir.path().join("gone.md");
    let app = open(
        cx,
        vec![
            art(2, "t_a", "report", &there.to_string_lossy(), "周报"),
            art(1, "t_b", "report", &gone.to_string_lossy(), "旧周报"),
        ],
    );
    // The newest is open.
    app.window(cx, |w, _| {
        assert_eq!(w.find("article-title").label(), Some("周报"));
        assert!(w.try_find("output-note").is_none());
        assert!(w.try_find("output-open").is_some());
    });
    app.window(cx, |w, cx| w.click(("output-row", 1usize), cx));
    app.window(cx, |w, _| {
        assert_eq!(w.find("output-note").label(), Some("文件已经不在了。"));
    });
    // A search over titles and tasks narrows the list and leaves the open one alone.
    app.window(cx, |w, cx| {
        w.click("library-search", cx);
        w.input("加重试", cx);
    });
    app.window(cx, |w, _| {
        assert_eq!(w.find(("output-row", 0usize)).label(), Some("周报"));
        assert!(w.try_find(("output-row", 1usize)).is_none());
        assert_eq!(w.find("article-title").label(), Some("旧周报"));
    });
}

#[gpui_kit::test]
fn a_relative_path_opens_in_the_folder_its_task_works_in(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("docs")).unwrap();
    std::fs::write(dir.path().join("docs/run.log"), "x").unwrap();
    std::fs::write(dir.path().join("docs/report.md"), "x").unwrap();
    let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = support::open(cx, support::sample());
    let (root, seen) = (dir.path().to_owned(), opened.clone());
    cx.update(|cx| {
        cx.set_global(OpenWith(std::sync::Arc::new(move |f| {
            seen.lock().unwrap().push(f.file.clone());
            (String::new(), Tone::Muted)
        })));
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, p| {
                Ok(match method {
                    "artifact.list" => json!({"items": [
                        art(3, "t_b", "report", "docs/run.log", "日志"),
                        art(2, "t_b", "report", "docs/report.md", "报告"),
                        art(1, "t_b", "report", "docs/gone.md", "没了"),
                    ]}),
                    "wiki.list" => json!({"items": []}),
                    "code.dir" => {
                        assert_eq!(p["taskId"], "t_b");
                        json!({"path": root, "kind": "worktree", "taskId": "t_b", "note": null})
                    }
                    _ => json!({}),
                })
            });
        });
    });
    app.go(cx, Route::Artifacts);
    // It is read here from that folder, and the button opens it from there.
    app.window(cx, |w, cx| {
        assert!(w.try_find("output-note").is_none());
        w.click("output-open", cx);
    });
    cx.run_until_parked();
    assert_eq!(*opened.lock().unwrap(), [dir.path().join("docs/run.log")]);
    // A Markdown file opens as a page of its own, not in the editor.
    app.window(cx, |w, cx| {
        assert!(w.try_find("output-not-opened").is_none());
        w.click(("output-row", 1usize), cx);
    });
    cx.run_until_parked();
    app.window(cx, |w, cx| w.click("output-open", cx));
    cx.run_until_parked();
    let path = dir.path().join("docs/report.md");
    let path = path.to_str().unwrap().to_owned();
    assert_eq!(app.route(cx), Route::Reader { path, line: None });
    assert_eq!(opened.lock().unwrap().len(), 1);
    app.go(cx, Route::Artifacts);
    app.window(cx, |w, cx| w.click(("output-row", 2usize), cx));
    cx.run_until_parked();
    app.window(cx, |w, cx| {
        assert_eq!(w.find("output-note").label(), Some("文件已经不在了。"));
        w.click("output-open", cx);
    });
    cx.run_until_parked();
    app.window(cx, |w, _| {
        let said = w.find("output-not-opened").label().map(str::to_owned);
        assert_eq!(said.as_deref(), Some("找不到文件 docs/gone.md"));
    });
    // The notice was about that click: gone when the person comes back.
    app.go(cx, Route::Home);
    app.go(cx, Route::Artifacts);
    app.window(cx, |w, _| {
        assert!(w.try_find("output-not-opened").is_none());
    });
}

#[gpui_kit::test]
fn the_task_page_forgets_a_missing_file_once_left(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(|method, _| {
                Ok(match method {
                    "artifact.list" => json!({"items": [
                        art(1, "t_root", "report", "docs/gone.md", "没了"),
                    ]}),
                    "code.dir" => json!({"path": "/nowhere", "kind": "plain"}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app.go(cx, Route::task("t_root"));
    app.window(cx, |w, cx| {
        w.click("link-af_00000000000000000000000000000001", cx);
    });
    cx.run_until_parked();
    app.window(cx, |w, _| {
        let said = w.find("task-notice").label().map(str::to_owned);
        assert_eq!(said.as_deref(), Some("找不到文件 docs/gone.md"));
    });
    app.go(cx, Route::Home);
    app.go(cx, Route::task("t_root"));
    app.window(cx, |w, _| assert!(w.try_find("task-notice").is_none()));
}

#[gpui_kit::test]
fn a_page_opens_in_the_app_but_never_a_script_that_looks_like_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("report.html"), "x").unwrap();
    std::fs::write(dir.path().join("run.command"), "x").unwrap();
    std::os::unix::fs::symlink(dir.path().join("run.command"), dir.path().join("fake.html"))
        .unwrap();
    let edited = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = support::open(cx, support::sample());
    let (root, seen) = (dir.path().to_owned(), edited.clone());
    cx.update(|cx| {
        cx.set_global(OpenWith(std::sync::Arc::new(move |f| {
            seen.lock().unwrap().push(f.file.clone());
            (String::new(), Tone::Muted)
        })));
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "artifact.list" => json!({"items": [
                        art(2, "t_b", "report", "report.html", "报告"),
                        art(1, "t_b", "report", "fake.html", "假的"),
                    ]}),
                    "wiki.list" => json!({"items": []}),
                    "code.dir" => {
                        json!({"path": root, "kind": "plain", "taskId": "t_b", "note": null})
                    }
                    _ => json!({}),
                })
            });
        });
    });
    app.go(cx, Route::Artifacts);
    let page = dir.path().canonicalize().unwrap().join("report.html");
    // The newest is on top: the page, then the script.
    for row in [0usize, 1] {
        app.go(cx, Route::Artifacts);
        app.window(cx, |w, cx| w.click(("output-row", row), cx));
        app.window(cx, |w, cx| w.click("output-open", cx));
        cx.run_until_parked();
        assert_eq!(cx.opened_path(), None);
        if row == 0 {
            let path = page.to_str().unwrap().to_owned();
            assert_eq!(app.route(cx), Route::Reader { path, line: None });
        } else {
            assert_eq!(app.route(cx), Route::Artifacts);
        }
    }
    assert_eq!(*edited.lock().unwrap(), [dir.path().join("fake.html")]);
}

/// Clicks the link that is all of its paragraph.
fn click_link(app: &support::TestApp, words: &str, cx: &mut TestAppContext) {
    app.window(cx, |w, cx| {
        let all = texts(w);
        let line = all.iter().find(|t| t.text() == words).expect("the link");
        let at = line.bounds().origin + point(px(6.), px(8.));
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_report_opens_web_pages_and_the_files_beside_it_and_nothing_else(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("report.md");
    let text = "[run](x-run:me)\n\n[web](https://a.b/c)\n\n[more](data.md#part)\n\n\
        ![chart](https://a.b/chart.png)\n";
    std::fs::write(&report, text).unwrap();
    std::fs::write(dir.path().join("data.md"), "x").unwrap();
    let app = open(
        cx,
        vec![art(1, "t_a", "report", &report.to_string_lossy(), "报告")],
    );
    click_link(&app, "run", cx);
    assert_eq!(cx.opened_url(), None);
    app.window(cx, |w, _| {
        let said = w.find("strip-words").label().map(str::to_owned);
        assert!(said.is_some_and(|s| s.contains("x-run:me")));
    });
    click_link(&app, "web", cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://a.b/c"));
    // A picture on the web is a link: reading a report tells nobody.
    app.window(cx, |w, _| {
        assert!(texts(w).iter().any(|t| t.text().contains("chart")));
    });
    click_link(&app, "more", cx);
    let path = dir.path().join("data.md").to_str().unwrap().to_owned();
    assert_eq!(app.route(cx), Route::Reader { path, line: None });
}

/// A list lost its numbers and a link its address on the way to the clipboard (exploratory HS231).
#[gpui_kit::test]
fn a_report_is_copied_as_it_was_written(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("report.md");
    let text = "## Costs\n\n1. One [bill](https://a.b/c)\n2. Two";
    std::fs::write(&report, text).unwrap();
    let app = open(
        cx,
        vec![art(1, "t_a", "report", &report.to_string_lossy(), "报告")],
    );
    app.window(cx, |w, cx| {
        let all = texts(w);
        let of = |words: &str| all.iter().find(|t| t.text() == words).expect("a line");
        let from = of("Costs").bounds().origin + point(px(1.), px(6.));
        let to = of("Two").bounds().bottom_right() - point(px(1.), px(4.));
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
        w.pointer_up(to, MouseButton::Left, cx);
    });
    cx.run_until_parked();
    app.window(cx, |w, cx| {
        w.dispatch_action(Box::new(gpui_kit::base::input::Copy), cx);
    });
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(text));
}

/// "Only tasks, web pages and files open, not #costs" (exploratory HS228).
#[gpui_kit::test]
fn a_link_to_a_heading_goes_there(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("report.md");
    let filler = "Words.\n\n".repeat(80);
    let text = format!("[costs](#costs)\n\n[nowhere](#nowhere)\n\n{filler}## Costs\n\n{filler}");
    std::fs::write(&report, text).unwrap();
    let app = open(
        cx,
        vec![art(1, "t_a", "report", &report.to_string_lossy(), "报告")],
    );
    let top = |cx: &mut TestAppContext| {
        app.window(cx, |w, _| {
            let all = texts(w);
            let line = all.iter().find(|t| t.text() == "Costs").expect("a heading");
            line.bounds().top()
        })
    };
    click_link(&app, "nowhere", cx);
    app.window(cx, |w, _| {
        let said = w.find("strip-words").label().map(str::to_owned);
        assert!(said.is_some_and(|s| s.contains("nowhere")));
    });
    let below = top(cx);
    click_link(&app, "costs", cx);
    app.window(cx, |w, _| assert!(w.try_find("strip-words").is_none()));
    assert!(top(cx) < px(200.) && below > px(800.), "{below:?}");
}

/// "The file is no longer there", of a report that was on the branch (exploratory HS195).
#[gpui_kit::test]
fn what_an_archived_task_made_is_read_from_its_branch(cx: &mut TestAppContext) {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("old.md"), "an older one").unwrap();
    let (root, asked) = (repo.path().to_owned(), std::sync::Arc::default());
    let seen: std::sync::Arc<std::sync::Mutex<Vec<Value>>> = std::sync::Arc::clone(&asked);
    let app = support::open(cx, support::sample());
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, p| {
                Ok(match method {
                    "artifact.list" => json!({"items": [
                        art(2, "t_gone", "report", "old.md", "报告"),
                        art(1, "t_gone", "evidence", "/h/worktrees/t_gone/shot.png", "截图"),
                    ]}),
                    "task.tree" => json!({"nodes": [
                        {"id": "t_gone", "title": "写报告", "archivedAt": "2026-12-22T00:00:00Z"},
                    ]}),
                    "code.dir" => json!({"path": root, "kind": "repo", "taskId": "t_gone",
                        "note": "its worktree was cleaned up"}),
                    "code.read" => {
                        seen.lock().unwrap().push(p["path"].clone());
                        let text = (p["path"] == "old.md").then_some("the newest");
                        json!({"content": text})
                    }
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app.go(cx, Route::Artifacts);
    cx.run_until_parked();
    app.window(cx, |w, cx| {
        assert!(w.try_find("output-note").is_none());
        // The checkout has an older one, which the button would open.
        assert!(w.try_find("output-open").is_none());
        assert_eq!(w.find("output-task").label(), Some("写报告（已归档）"));
        w.click(("output-row", 1usize), cx);
    });
    cx.run_until_parked();
    app.window(cx, |w, _| {
        let said = w.find("output-note").label().map(str::to_owned);
        assert!(said.unwrap().contains("在它的分支上"));
    });
    assert_eq!(*asked.lock().unwrap(), ["old.md", "shot.png"]);
}

#[gpui_kit::test]
fn the_arrows_open_the_next_output_found(cx: &mut TestAppContext) {
    let items = [(3, "第一个"), (2, "别的"), (1, "第二个")];
    let items = items.map(|(n, title)| art(n, "t_a", "evidence", "全过", title));
    let app = open(cx, items.to_vec());
    let title = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        app.window(cx, |w, _| {
            let title = w.find("article-title");
            title.label().unwrap_or_default().to_owned()
        })
    };
    assert_eq!(title(cx), "第一个");
    app.window(cx, |w, cx| w.press("down", cx));
    assert_eq!(title(cx), "别的");
    app.window(cx, |w, cx| w.press("secondary-f", cx));
    app.window(cx, |w, cx| w.input("第", cx));
    app.window(cx, |w, cx| w.press("down", cx));
    assert_eq!(title(cx), "第一个", "the open one was not among them");
    app.window(cx, |w, cx| w.press("down", cx));
    assert_eq!(title(cx), "第二个");
}

/// A click on the switch left the keys with the switch (12/27).
#[gpui_kit::test]
fn the_arrows_work_after_a_change_of_shelf(cx: &mut TestAppContext) {
    let items = [(2, "第一个"), (1, "第二个")];
    let items = items.map(|(n, title)| art(n, "t_a", "evidence", "全过", title));
    let app = open(cx, items.to_vec());
    for shelf in ["知识", "成品"] {
        app.window(cx, |w, cx| support::click_label(w, shelf, cx));
        cx.run_until_parked();
    }
    app.window(cx, |w, cx| w.press("down", cx));
    cx.run_until_parked();
    app.window(cx, |w, _| {
        assert_eq!(w.find("article-title").label(), Some("第二个"));
    });
}

/// The shelf showed what the file was when it was opened, also after a while away (12/27).
#[gpui_kit::test]
fn a_file_written_again_is_read_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join("week.md");
    std::fs::write(&there, "first").unwrap();
    let art = art(1, "t_a", "report", &there.to_string_lossy(), "周报");
    let app = open(cx, vec![art]);
    let note = |cx: &mut TestAppContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(3));
        cx.run_until_parked();
        app.window(cx, |w, _| {
            let note = w.try_find("output-note");
            note.and_then(|n| n.label().map(str::to_owned))
        })
    };
    assert_eq!(note(cx), None);
    std::fs::write(&there, "").unwrap();
    assert_eq!(note(cx).as_deref(), Some("文件是空的。"));
    std::fs::remove_file(&there).unwrap();
    assert_eq!(note(cx).as_deref(), Some("文件已经不在了。"));
    std::fs::write(&there, "back").unwrap();
    assert_eq!(note(cx), None);
    // Not while another page is shown, but on the way back.
    app.go(cx, Route::Home);
    std::fs::write(&there, "").unwrap();
    app.go(cx, Route::Artifacts);
    assert_eq!(note(cx).as_deref(), Some("文件是空的。"));
}

/// Two tasks of one name in two repositories made files nobody could tell apart (12/28).
#[gpui_kit::test]
fn an_output_names_its_repository_when_there_are_several(cx: &mut TestAppContext) {
    let app = open(cx, vec![art(1, "t_a", "report", "/w/web/a.md", "周报")]);
    app.window(cx, |w, _| {
        assert!(w.try_find_by_label("web · 加重试").is_none());
    });
    let mut data = support::sample();
    let mut other = data.nodes[0].clone();
    other.id = "t_other".into();
    data.nodes[0].repo = Some("/w/web".into());
    other.repo = Some("/w/api".into());
    data.nodes.push(other);
    app.set_data(cx, data);
    app.window(cx, |w, _| {
        assert!(w.find_by_label("web · 加重试").visible());
    });
}
