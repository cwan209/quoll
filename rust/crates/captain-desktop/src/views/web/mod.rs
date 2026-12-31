//! A web page an agent made, shown in place: Luke 12/25, so that a report or a site needs no switch to
//! the browser. What the page may do is `captain_web`'s part.

#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod host;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod page;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod view;

/// The keys that lead away from a view of the system's work in it too, whatever it does with keys.
#[cfg(target_os = "macos")]
pub fn keep_keys(view: &gpui_kit::NativeView) {
    use crate::app::{nav, shell, tab_keys, task_keys, window_keys};
    view.reserve_action::<nav::GoHome>();
    view.reserve_action::<nav::GoBack>();
    view.reserve_action::<nav::GoForward>();
    view.reserve_action::<tab_keys::ShowTab>();
    view.reserve_action::<task_keys::TaskAbove>();
    view.reserve_action::<task_keys::TaskBelow>();
    view.reserve_action::<task_keys::LastTask>();
    view.reserve_action::<task_keys::LastTaskBack>();
    view.reserve_action::<shell::NewTask>();
    view.reserve_action::<shell::Search>();
    view.reserve_action::<shell::Settings>();
    view.reserve_action::<shell::ToggleTerminal>();
    view.reserve_action::<shell::Quit>();
    view.reserve_action::<window_keys::CloseWindow>();
    view.reserve_action::<window_keys::Minimize>();
    view.reserve_action::<window_keys::FullScreen>();
    view.reserve_action::<window_keys::HideApp>();
    view.reserve_action::<window_keys::HideOthers>();
    view.reserve_action::<shell::LargerText>();
    view.reserve_action::<shell::SmallerText>();
    view.reserve_action::<shell::NormalText>();
}
