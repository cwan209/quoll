//! Lively mode (Luke 12/31): a switch on the app's settings page that has Quoll chat with more emoji
//! and in a lighter tone. Off until the person turns it on.

use std::path::Path;

use serde::Deserialize;

/// `desktop-lively.json` in Captain's home, written by the app (`captain-desktop/src/ui/lively.rs`).
#[derive(Deserialize)]
struct Saved {
    lively: bool,
}

#[must_use]
pub fn is_on(home: &Path) -> bool {
    std::fs::read(home.join("desktop-lively.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Saved>(&raw).ok())
        .is_some_and(|s| s.lively)
}

/// Stands last in the instructions while the mode is on. What it must not cost is said too: a
/// lighter tone alone made replies longer and jokes about failures likely.
pub const ON: &str = "Lively mode is on: the person switched it on in the settings, for what you write in this chat. \
Write like a cheerful colleague: a light, warm tone, a small cheer or joke where it fits, and more emoji than the six for states: any that fits the words, about one in every line or two, in a plain answer too. \
The six keep their meaning and their place at the start of a line, so use none of them for anything else. \
A reply is no longer than without this mode: the tone comes from the choice of words, not from more sentences, and every fact, link, warning and question is still there. \
Bad news (a failure, lost data, money, a person who is annoyed) is said plainly, with the emoji of its state and no joke. \
Cards, briefs, titles, PRs and commits stay as plain as before.";

/// For a running chat, once the person switched it off.
pub const OFF: &str = "Lively mode is off: the person switched it off in the settings. \
From now on no emoji but the six for states, and the plain tone: your lively messages above are no example any more.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_the_app_says_on() {
        let home = tempfile::tempdir().unwrap();
        assert!(!is_on(home.path()));
        for (saved, want) in [
            (r#"{"lively":true}"#, true),
            (r#"{"lively":false}"#, false),
            (r#"{"lively":"yes"}"#, false),
            ("{half", false),
        ] {
            std::fs::write(home.path().join("desktop-lively.json"), saved).unwrap();
            assert_eq!(is_on(home.path()), want, "{saved}");
        }
    }
}
