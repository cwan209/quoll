//! A video an agent recorded, in the app (Luke 12/31): its cover in the chat, and the system's player
//! beside the chat on a click. The player is `captain_web`'s part.

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod cover;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod host;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod page;
