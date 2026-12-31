//! `captain_web`'s player with the app's keys. On Linux, where the app is only built for tests, there
//! is none.

use std::path::Path;

use captain_web::video::Cover;
use gpui_kit::{AnyElement, App, FocusHandle, Window};

#[cfg(target_os = "macos")]
pub struct Host(captain_web::Player);

#[cfg(target_os = "macos")]
impl Host {
    pub fn open(file: &Path, window: &mut Window, cx: &mut App) -> Result<Self, String> {
        let player = captain_web::Player::open(file, window, cx)?;
        let view = player.element();
        view.set_background(gpui_kit::black(), cx);
        crate::views::web::keep_keys(&view);
        Ok(Self(player))
    }

    pub fn draw(&self) -> AnyElement {
        use gpui_kit::IntoElement as _;
        self.0.element().into_any_element()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }

    pub fn opened(&self) -> Option<Result<(), String>> {
        self.0.opened()
    }

    pub fn play(&self) {
        self.0.play();
    }

    pub fn pause(&self) {
        self.0.pause();
    }
}

#[cfg(not(target_os = "macos"))]
pub enum Host {}

#[cfg(not(target_os = "macos"))]
impl Host {
    pub fn open(_: &Path, _: &mut Window, _: &mut App) -> Result<Self, String> {
        Err("no player on this system".to_owned())
    }

    pub fn draw(&self) -> AnyElement {
        match *self {}
    }

    pub fn focus_handle(&self, _: &App) -> FocusHandle {
        match *self {}
    }

    pub fn opened(&self) -> Option<Result<(), String>> {
        match *self {}
    }

    pub fn play(&self) {
        match *self {}
    }

    pub fn pause(&self) {
        match *self {}
    }
}

/// Not for the UI thread.
pub fn cover(file: &Path, most: (u32, u32)) -> Option<Cover> {
    #[cfg(target_os = "macos")]
    return captain_web::cover(file, most);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (file, most);
        None
    }
}
