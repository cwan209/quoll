//! Turns what a person says into text, on this machine: nothing said here leaves it.
//!
//! It knows nothing about tasks or windows. The app gives it the names that may be said and gets text
//! back; what happens with that text is for the person to decide.

#[cfg(all(target_os = "macos", feature = "engine"))]
mod engine;
#[cfg(target_os = "macos")]
mod mic;
pub mod model;
pub mod sound;
pub mod spoken;
pub mod worker;

/// Whether this build can hear at all: only macOS, and only with the engine compiled in.
pub const CAN_HEAR: bool = cfg!(all(target_os = "macos", feature = "engine"));

/// The microphone and the speech model of this machine.
#[cfg(all(target_os = "macos", feature = "engine"))]
#[must_use]
pub fn hear(model: std::path::PathBuf) -> worker::Voice {
    worker::Voice::new(Box::new(mic::open), Box::new(move || engine::load(&model)))
}
