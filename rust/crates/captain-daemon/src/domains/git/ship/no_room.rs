//! A computer that has no room for one more program or open file. It passes when something else
//! ends, so a delivery that met it is tried again by itself like one without a network: two
//! finished tasks each had a card, and the push went through some minutes later (Luke, 12/29).

/// How the system says it, in lower case; git and ssh pass its words on.
const FULL: [&str; 3] = [
    "too many open files",
    "resource temporarily unavailable",
    "cannot allocate memory",
];

/// Starts the note on a finished task that could not be delivered for now.
pub(super) const ROOM_NOTE: &str = "The computer had no room for another program or open file: ";

pub(crate) fn is_no_room(why: &str) -> bool {
    let why = why.to_lowercase();
    FULL.iter().any(|w| why.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_computer_is_known_by_the_systems_words() {
        for why in [
            "Could not push x to origin: Too many open files in system (os error 23)",
            "Could not push x to origin: Too many open files (os error 24)",
            "error: cannot fork() for ssh: Resource temporarily unavailable",
        ] {
            assert!(is_no_room(why), "{why}");
        }
        for why in [
            "! [rejected] x -> x (fetch first)",
            "Could not resolve host: github.com",
            "No space left on device",
        ] {
            assert!(!is_no_room(why), "{why}");
        }
    }
}
