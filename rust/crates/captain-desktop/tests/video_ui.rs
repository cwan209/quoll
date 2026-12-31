//! Headless tests of a video beside the chat (Luke 12/31). There is no player here, so the page says so.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::path::PathBuf;

use captain_desktop::app::routes::Route;
use captain_desktop::views::home::beside;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

fn settle(app: &support::TestApp, cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        app.window(cx, |_, _| ());
    }
}

fn video(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    let file = dir.path().canonicalize().unwrap().join(name);
    std::fs::write(&file, b"\0\0\0\x20ftypisom and no more").unwrap();
    file
}

#[gpui_kit::test]
fn a_video_that_is_gone_says_so_and_other_pages_leave_it_to_the_system(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let file = video(&dir, "a.mp4");
    let app = support::open_wide(cx, support::sample(), 1280.);
    app.go(cx, Route::Archive);
    assert!(!cx.update(|cx| beside::show_video(file.clone(), cx)));
    app.go(cx, Route::Home);
    assert!(cx.update(|cx| beside::show_video(file.clone(), cx)));
    settle(&app, cx);
    app.window(cx, |w, cx| {
        assert_eq!(w.find("beside-name").label(), Some("a.mp4"));
        w.click("video-system", cx);
    });
    assert_eq!(cx.opened_path(), Some(file.clone()));
    std::fs::remove_file(&file).unwrap();
    assert!(cx.update(|cx| beside::show_video(file, cx)));
    settle(&app, cx);
    app.window(cx, |w, _| {
        let said = w.find("video-failed").label().unwrap().to_owned();
        assert!(said.contains("文件不在了"), "{said}");
    });
}
