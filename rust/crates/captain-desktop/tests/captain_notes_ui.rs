//! Headless tests of notes on a diagram of Quoll's chat: a click writes one, it waits above the message
//! box, goes with the next message and comes back with it.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use captain_desktop::ui::diagram::annotate::notes;
use captain_desktop::ui::diagram::notes::Note;
use captain_desktop::ui::diagram::page::PictureFile;
use captain_desktop::ui::diagram::regions::area;
use captain_desktop::views::home::beside;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};
use serde_json::json;

const CHART: &str = "```mermaid\ngraph TD\n  A[借书] -->|两周后| B[还书]\n```";

/// Home with a diagram of Quoll's, open beside the chat.
fn open(cx: &mut TestAppContext) -> support::TestApp {
    let app = home(cx);
    app.window(cx, |w, cx| w.click("diagram-0", cx));
    settle(&app, cx);
    app
}

fn home(cx: &mut TestAppContext) -> support::TestApp {
    let app = support::open_wide(cx, support::sample(), 1440.);
    says(&app, &[("assistant_text", CHART)], cx);
    app
}

/// The chat is now these messages, by their kind and words.
fn says(app: &support::TestApp, all: &[(&str, &str)], cx: &mut TestAppContext) {
    let items: Vec<_> = (all.iter().enumerate())
        .map(|(i, (kind, body))| {
            json!({"id": format!("m_{i}"), "runId": "r_1", "turnId": format!("t_{i}"),
                "origin": "user", "kind": kind, "body": body, "ok": null,
                "createdAt": format!("2026-12-22T00:00:0{i}Z")})
        })
        .collect();
    let page = json!({"nextCursor": null, "items": items});
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(if m == "captain.history" {
                    page.clone()
                } else {
                    json!({})
                })
            });
            let mut d = s.data().clone();
            *d.bumps.entry("captain".into()).or_default() += 1;
            s.set_data(d, cx);
        });
    });
    cx.run_until_parked();
    app.window(cx, |_, _| ());
}

fn settle(app: &support::TestApp, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    app.window(cx, |_, _| ());
    app.window(cx, |_, _| ());
}

/// A place in the picture, from its top (0) to its bottom (1), in the middle across.
fn at(app: &support::TestApp, down: f32, cx: &mut TestAppContext) -> Point<Pixels> {
    let sheet = app.window(cx, |w, _| w.find("diagram-sheet").bounds());
    point(sheet.center().x, sheet.top() + sheet.size.height * down)
}

fn click(app: &support::TestApp, down: f32, cx: &mut TestAppContext) {
    let at = at(app, down, cx);
    app.window(cx, |w, cx| {
        w.pointer_move(at, None, cx);
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
    });
    settle(app, cx);
}

fn write(app: &support::TestApp, words: &str, key: &str, cx: &mut TestAppContext) {
    app.window(cx, |w, cx| w.input(words, cx));
    app.window(cx, |w, cx| w.press(key, cx));
    settle(app, cx);
}

fn label(app: &support::TestApp, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
    app.window(cx, |w, _| {
        let found = w.try_find(id)?;
        Some(found.label().unwrap_or_default().to_owned())
    })
}

/// The text of every message sent.
fn sent(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<String> {
    app.calls(cx)
        .iter()
        .filter(|c| !matches!(c.method.as_str(), "captain.history" | "captain.recall"))
        .filter_map(|c| c.params["text"].as_str().map(str::to_owned))
        .collect()
}

const FIRST: f32 = 0.1;
const LINE: f32 = 0.5;
const LAST: f32 = 0.9;

#[gpui_kit::test]
fn notes_go_with_the_next_message(cx: &mut TestAppContext) {
    let app = open(cx);
    click(&app, LAST, cx);
    assert_eq!(label(&app, "diagram-note-box", cx).as_deref(), Some("还书"));
    write(&app, "提醒一句", "enter", cx);
    assert_eq!(label(&app, "diagram-note-box", cx), None);
    assert!(label(&app, "diagram-note-1", cx).is_some());
    assert_eq!(
        label(&app, "captain-note-0", cx).as_deref(),
        Some("还书 提醒一句")
    );

    click(&app, LINE, cx);
    assert_eq!(
        label(&app, "diagram-note-box", cx).as_deref(),
        Some("借书 → 还书（两周后）")
    );
    write(&app, "改成一周", "enter", cx);

    // The keys are the message's again, and Enter sends it all.
    write(&app, "其他不变", "enter", cx);
    assert_eq!(
        sent(&app, cx),
        [
            "图上批注，流程图「借书」：\n1. **还书**：提醒一句\n2. **借书 → 还书（两周后）**：改成一周\n\n其他不变"
        ]
    );
    assert_eq!(label(&app, "captain-notes", cx), None);
    assert_eq!(label(&app, "diagram-note-1", cx), None);
}

/// The open diagram is the one Quoll drew again, but not under a note that is being written.
#[gpui_kit::test]
fn the_open_diagram_follows_the_answer(cx: &mut TestAppContext) {
    const NOTES: &str = "图上批注，流程图「借书」：\n1. **还书**：提醒一句";
    const NEW: &str = "```mermaid\ngraph TD\n  A[借书] -->|两周后| B[提醒还书]\n```";
    let app = open(cx);
    let old = ("assistant_text", CHART);
    let noted = ("user_text", NOTES);
    says(&app, &[old, noted], cx);
    click(&app, FIRST, cx);
    app.window(cx, |w, cx| w.input("先登记", cx));
    says(&app, &[old, noted, ("assistant_text", NEW)], cx);
    settle(&app, cx);
    assert_eq!(label(&app, "diagram-note-box", cx).as_deref(), Some("借书"));
    app.window(cx, |w, cx| w.press("enter", cx));
    settle(&app, cx);
    assert_eq!(
        label(&app, "captain-note-0", cx).as_deref(),
        Some("借书 先登记")
    );
    click(&app, LAST, cx);
    assert_eq!(
        label(&app, "diagram-note-box", cx).as_deref(),
        Some("提醒还书")
    );
}

#[gpui_kit::test]
fn an_open_picture_written_again_is_read_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ui.png");
    image::GrayImage::new(200, 100).save(&path).unwrap();
    let app = home(cx);
    cx.update(|cx| assert!(beside::show_picture(PictureFile::read(&path), cx)));
    settle(&app, cx);
    let shape = |cx: &mut TestAppContext| {
        let size = app.window(cx, |w, _| w.find("diagram-sheet").bounds().size);
        size.width / size.height
    };
    assert!((shape(cx) - 2.).abs() < 0.1);
    image::GrayImage::new(100, 100).save(&path).unwrap();
    let all = [("assistant_text", CHART), ("assistant_text", "改好了")];
    says(&app, &all, cx);
    settle(&app, cx);
    assert!((shape(cx) - 1.).abs() < 0.1);
}

#[gpui_kit::test]
fn notes_alone_are_a_message(cx: &mut TestAppContext) {
    let app = open(cx);
    click(&app, FIRST, cx);
    write(&app, "先登记", "enter", cx);
    app.window(cx, |w, cx| w.press("enter", cx));
    settle(&app, cx);
    assert_eq!(
        sent(&app, cx),
        ["图上批注，流程图「借书」：\n1. **借书**：先登记"]
    );
}

#[gpui_kit::test]
fn a_note_is_changed_dropped_and_taken_off(cx: &mut TestAppContext) {
    let app = open(cx);
    click(&app, FIRST, cx);
    write(&app, "不要", "escape", cx);
    // Esc closed the box, not the diagram, and left nothing.
    assert!(label(&app, "beside", cx).is_some());
    assert_eq!(label(&app, "captain-notes", cx), None);

    click(&app, FIRST, cx);
    write(&app, "一", "enter", cx);
    click(&app, FIRST, cx);
    app.window(cx, |w, cx| w.press("end", cx));
    write(&app, "二", "enter", cx);
    assert_eq!(
        label(&app, "captain-note-0", cx).as_deref(),
        Some("借书 一二")
    );

    app.window(cx, |w, cx| w.click("captain-note-remove-0", cx));
    settle(&app, cx);
    assert_eq!(label(&app, "captain-notes", cx), None);
    assert_eq!(label(&app, "diagram-note-1", cx), None);
}

#[gpui_kit::test]
fn a_half_written_note_is_kept_by_the_next_click_and_the_close(cx: &mut TestAppContext) {
    let app = open(cx);
    click(&app, FIRST, cx);
    app.window(cx, |w, cx| w.input("甲", cx));
    click(&app, LAST, cx);
    assert_eq!(
        label(&app, "captain-note-0", cx).as_deref(),
        Some("借书 甲")
    );
    app.window(cx, |w, cx| w.input("乙", cx));
    app.window(cx, |w, cx| w.click("beside-close", cx));
    settle(&app, cx);
    assert_eq!(
        label(&app, "captain-note-1", cx).as_deref(),
        Some("还书 乙")
    );
}

/// A drag that starts on a box moves the picture and writes nothing.
#[gpui_kit::test]
fn a_drag_writes_no_note(cx: &mut TestAppContext) {
    let app = open(cx);
    let from = at(&app, FIRST, cx);
    app.window(cx, |w, cx| {
        let to = from + point(px(20.), px(10.));
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
        w.pointer_up(to, MouseButton::Left, cx);
    });
    settle(&app, cx);
    assert_eq!(label(&app, "diagram-note-box", cx), None);
}

/// A picture file has no boxes: a click is a point, ⇧ with a drag frames a part, and Quoll gets a
/// copy with the numbers on it.
#[gpui_kit::test]
fn a_picture_file_takes_notes_on_a_point_and_a_part(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ui.png");
    image::GrayImage::new(200, 100).save(&path).unwrap();
    let app = home(cx);
    cx.update(|cx| {
        let file = PictureFile::read(&path);
        assert!(beside::show_picture(file, cx));
    });
    settle(&app, cx);

    click(&app, 0.5, cx);
    write(&app, "字太小", "enter", cx);
    assert_eq!(
        label(&app, "captain-note-0", cx).as_deref(),
        Some("图上一处 字太小")
    );
    assert!(label(&app, "diagram-note-1", cx).is_some());

    let (from, to) = (
        at(&app, 0.2, cx),
        at(&app, 0.8, cx) + point(px(50.), px(0.)),
    );
    app.window(cx, |w, cx| {
        w.change_modifiers(Modifiers::shift(), cx);
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
        w.pointer_up(to, MouseButton::Left, cx);
        w.change_modifiers(Modifiers::default(), cx);
    });
    settle(&app, cx);
    write(&app, "换个颜色", "enter", cx);
    write(&app, "先改这两处", "enter", cx);
    settle(&app, cx);

    let sent = sent(&app, cx);
    let (text, copy) = sent[0].rsplit_once("\n\n![").unwrap();
    let head = format!("图上批注，图片「ui.png」{}：\n", path.display());
    let rest = text.strip_prefix(&head).unwrap();
    let places: Vec<&str> = rest.split("**").collect();
    let [_, point, first, part, last] = places[..] else {
        panic!("{rest}");
    };
    assert_eq!((first, last), ("：字太小\n2. ", "：换个颜色\n\n先改这两处"));
    // The click is on whole pixels of the window, so it is off by a little.
    let near = |at: f32, wish: f32| (at - wish).abs() < 1.;
    let at = area(point, (100., 100.)).unwrap().rect();
    assert!(near(at.x, 50.) && near(at.y, 50.), "{rest}");
    let at = area(part, (100., 100.)).unwrap().rect();
    assert!(
        near(at.x, 50.) && near(at.y, 20.) && near(at.h, 60.),
        "{rest}"
    );
    let copy = copy.split_once("](").unwrap().1.trim_end_matches(')');
    assert!(copy.contains("/noted/"), "{copy}");
    assert_eq!(imagesize::size(copy).unwrap().width, 200);
}

#[gpui_kit::test]
fn a_waiting_note_goes_with_the_message_and_can_be_taken_off(cx: &mut TestAppContext) {
    let app = home(cx);
    for (what, words) in [("还书", "提醒一句"), ("借书", "先登记")] {
        let note = Note {
            about: "流程图「借书」".into(),
            what: what.into(),
            words: words.into(),
        };
        cx.update(|cx| {
            let all = notes(cx);
            all.update(cx, |n, cx| {
                n.put(note);
                cx.notify();
            });
        });
    }
    settle(&app, cx);
    assert_eq!(
        label(&app, "captain-note-1", cx).as_deref(),
        Some("借书 先登记")
    );
    app.window(cx, |w, cx| w.click("captain-note-remove-0", cx));
    settle(&app, cx);
    assert_eq!(label(&app, "captain-note-1", cx), None);
    app.window(cx, |w, cx| w.click("captain-input", cx));
    write(&app, "好了", "enter", cx);
    assert_eq!(
        sent(&app, cx),
        ["图上批注，流程图「借书」：\n1. **借书**：先登记\n\n好了"]
    );
    assert_eq!(label(&app, "captain-notes", cx), None);
}
