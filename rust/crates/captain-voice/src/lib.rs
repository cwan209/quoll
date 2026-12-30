//! Turns what a person says into text, on this machine: nothing said here leaves it.
//!
//! It knows nothing about tasks or windows. The app gives it the names that may be said and gets text
//! back; what happens with that text is for the person to decide.

pub mod model;
pub mod sound;
pub mod spoken;
pub mod worker;
