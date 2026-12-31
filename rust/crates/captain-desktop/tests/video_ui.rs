//! Headless tests of a video Quoll names in the chat (Luke 12/31): its cover, and the click that plays
//! it beside the chat. There is no player here, so the page says so.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::path::PathBuf;

use captain_desktop::app::routes::Route;
use captain_desktop::views::home::beside;
use captain_desktop::views::video::cover;
use captain_web::video::Cover;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;

fn say(app: &support::TestApp, text: &str, cx: &mut TestAppContext) {
    let page = json!({"nextCursor": null, "items": [
        {"id": "m_1", "runId": "r_1", "turnId": "t_1", "origin": "user", "kind": "assistant_text",
            "body": text, "ok": null, "createdAt": "2026-12-22T00:00:00Z"}
    ]});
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
    settle(app, cx);
}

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
fn a_video_shows_its_cover_and_a_click_plays_it_beside_the_chat(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (video(&dir, "登录 1.mp4"), video(&dir, "b.mov"));
    let app = support::open_wide(cx, support::sample(), 1280.);
    let text = format!(
        "[登录](<{}>)，还有 `{}`，没有 /tmp/gone/c.mp4",
        a.display(),
        b.display()
    );
    say(&app, &text, cx);
    let high = app.window(cx, |w, _| {
        assert_eq!(w.find("captain-video-0-0").label(), Some("视频 登录 1.mp4"));
        assert_eq!(w.find("captain-video-0-1").label(), Some("视频 b.mov"));
        assert!(w.try_find("captain-video-0-2").is_none());
        w.find("captain-msg-0").bounds().size.height
    });

    // Its picture comes: nothing moves.
    let stamp = captain_desktop::views::reader::file::stamp(&a);
    let of = cover::Video {
        path: a.clone(),
        stamp,
    };
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(36, 64)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let made = Cover {
        png: png.into_inner(),
        seconds: 65,
    };
    cx.update(|cx| cover::covers(cx).update(cx, |c, cx| c.keep(&of, made, cx)));
    settle(&app, cx);
    app.window(cx, |w, _| {
        assert_eq!(
            w.find("captain-video-0-0").label(),
            Some("视频 登录 1.mp4，1:05")
        );
        assert_eq!(w.find("captain-msg-0").bounds().size.height, high);
        // An upright picture stays inside its box.
        let picture = w.find("captain-video-0-0-picture").bounds();
        assert_eq!(picture.size.height, gpui_kit::px(180.));
    });

    app.window(cx, |w, cx| w.click("captain-video-0-0", cx));
    settle(&app, cx);
    assert_eq!(app.route(cx), Route::Home);
    app.window(cx, |w, _| {
        assert_eq!(w.find("beside-name").label(), Some("登录 1.mp4"));
        let said = w.find("video-failed").label().unwrap().to_owned();
        assert!(said.starts_with("这里播放不了"), "{said}");
    });
    app.window(cx, |w, cx| w.click("video-system", cx));
    assert_eq!(cx.opened_path(), Some(a));
    app.window(cx, |w, cx| w.click("beside-close", cx));
    app.window(cx, |w, _| assert!(w.try_find("video-view").is_none()));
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
