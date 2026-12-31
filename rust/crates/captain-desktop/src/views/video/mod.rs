//! A video an agent recorded, in the app (Luke 12/31): the system's player beside the chat. The player
//! is `captain_web`'s part.

#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod host;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod page;
