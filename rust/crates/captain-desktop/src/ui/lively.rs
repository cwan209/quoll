//! Lively mode (Luke 12/31): whether Quoll chats with more emoji and in a lighter tone. Off until
//! the person turns it on. The daemon reads the file with each message
//! (`captain-daemon/src/domains/captain/lively.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::saved;

#[derive(Serialize, Deserialize)]
struct Saved {
    lively: bool,
}

#[must_use]
pub fn path(captain_home: &Path) -> PathBuf {
    captain_home.join("desktop-lively.json")
}

#[must_use]
pub fn load(file: &Path) -> bool {
    saved::read::<Saved>(file).is_some_and(|s| s.lively)
}

pub fn save(file: &Path, lively: bool) {
    saved::write(file, &Saved { lively });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_it_is_turned_on() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let f = path(dir.path());
        assert!(!load(&f));
        for on in [true, false] {
            save(&f, on);
            assert_eq!(load(&f), on);
        }
        // What the daemon reads.
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        assert_eq!(text, r#"{"lively":false}"#);
    }
}
