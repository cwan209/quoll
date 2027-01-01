//! 看过: which changed files the person has read, kept in `<captain home>/desktop-code-seen.json`.
//! A tick is for the change as it was read. Once the agent changes the file again it is gone by
//! itself, as on GitHub: a review never counts what nobody has read.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::model::ChangedFile;
use crate::ui::saved;

/// By path, then whose change of it: a mark of the change that was read.
type Files = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    No,
    Seen,
    /// It was read, and changed since.
    Stale,
}

/// `file`: none in tests, which write nothing.
#[derive(Debug, Default)]
pub struct Ticks {
    /// By the task whose page it is.
    pages: BTreeMap<String, Files>,
    file: Option<PathBuf>,
}

#[cfg(any(target_os = "macos", captain_desktop_linux))]
impl gpui_kit::Global for Ticks {}

#[must_use]
pub fn path(captain_home: &Path) -> PathBuf {
    captain_home.join("desktop-code-seen.json")
}

/// The change of a file in one word. Only its changed lines count: the unchanged ones around them
/// move whenever another subtask is merged. A file without lines goes by what the list says of it.
#[must_use]
pub fn mark(file: &ChangedFile, patch: Option<&str>) -> String {
    let mut n: u64 = 0xcbf2_9ce4_8422_2325;
    // FNV-1a: std's own hash may differ in the next version of the app.
    let mut add = |bytes: &[u8]| {
        for b in bytes {
            n = (n ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    match patch.and_then(|p| Some(&p[p.find("@@ ")?..])) {
        Some(hunks) => {
            for line in hunks.lines().filter(|l| l.starts_with(['+', '-'])) {
                add(line.as_bytes());
                add(b"\n");
            }
        }
        None => add(format!("{:?}", (file.status, file.additions, file.deletions)).as_bytes()),
    }
    format!("{n:016x}")
}

impl Ticks {
    #[must_use]
    pub fn kept_in(file: PathBuf) -> Self {
        Self {
            pages: saved::read(&file).unwrap_or_default(),
            file: Some(file),
        }
    }

    /// The same change is seen wherever it stands: under its subtask, or in the list by folder.
    #[must_use]
    pub fn of(&self, page: &str, task: &str, path: &str, mark: &str) -> Tick {
        let Some(seen) = self.pages.get(page).and_then(|p| p.get(path)) else {
            return Tick::No;
        };
        if seen.values().any(|m| m == mark) {
            Tick::Seen
        } else if seen.contains_key(task) {
            Tick::Stale
        } else {
            Tick::No
        }
    }

    pub fn set(&mut self, page: &str, task: &str, path: &str, mark: &str, seen: bool) {
        let files = self.pages.entry(page.to_owned()).or_default();
        let marks = files.entry(path.to_owned()).or_default();
        if seen {
            marks.insert(task.to_owned(), mark.to_owned());
        } else {
            marks.retain(|_, m| m != mark);
        }
        if marks.is_empty() {
            files.remove(path);
        }
        if files.is_empty() {
            self.pages.remove(page);
        }
        if let Some(file) = &self.file {
            saved::write(file, &self.pages);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n";

    #[test]
    fn a_tick_is_for_the_change_as_it_was_read() {
        let f = ChangedFile::default();
        let was = mark(&f, Some(PATCH));
        // Another subtask's merge moved the lines around it.
        let moved = PATCH
            .replace("-1,2 +1,2", "-9,2 +9,2")
            .replace("keep", "kept");
        assert_eq!(mark(&f, Some(&moved)), was);
        let now = mark(&f, Some(&PATCH.replace("+new", "+newer")));
        assert_ne!(now, was);

        let dir = tempfile::tempdir().unwrap();
        let mut t = Ticks::kept_in(path(dir.path()));
        assert_eq!(t.of("t", "t_1", "x", &was), Tick::No);
        t.set("t", "t_1", "x", &was, true);
        let again = Ticks::kept_in(path(dir.path()));
        assert_eq!(again.of("t", "t_1", "x", &was), Tick::Seen);
        assert_eq!(again.of("t", "t", "x", &was), Tick::Seen, "by folder too");
        assert_eq!(again.of("t", "t_1", "x", &now), Tick::Stale);
        assert_eq!(again.of("t", "t_2", "x", &now), Tick::No, "never read");
        t.set("t", "t_1", "x", &was, false);
        assert_eq!(t.of("t", "t_1", "x", &was), Tick::No);
        assert!(t.pages.is_empty());
    }

    #[test]
    fn a_file_without_lines_goes_by_its_counts() {
        let f = |n| ChangedFile {
            additions: Some(n),
            ..ChangedFile::default()
        };
        assert_eq!(mark(&f(1), None), mark(&f(1), None));
        assert_ne!(mark(&f(1), None), mark(&f(2), None));
    }
}
