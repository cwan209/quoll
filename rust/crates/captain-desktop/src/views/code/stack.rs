//! All changed files on one page: the text the diff is given for each, and where its place is after
//! the text changed.
//!
//! The diff tells files apart by their path alone, and the same file can stand on the page once for
//! each subtask that changed it. So each goes in under a name that starts with its task's id.

use std::sync::Arc;

#[cfg(any(target_os = "macos", captain_desktop_linux))]
use gpui_kit::component::diff::DiffLineRange;

use super::boilerplate::Roll;
use super::choices::Look;
use super::model::{ChangedFile, FileStatus};
use super::sections::Head;
use super::ticks;

/// A file on the page, or what stands over a subtask's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Whose change it is.
    pub task: String,
    pub file: ChangedFile,
    /// Its patch with the whole file in it. `None`: binary, or too long to come with the others.
    pub text: Option<Arc<str>>,
    /// The end of the patch is missing.
    pub cut: bool,
    pub head: Option<Head>,
    /// The line that stands for the boilerplate after it.
    pub roll: Option<Roll>,
    /// One of the files such a line stands for.
    pub rolled: bool,
    /// What to read first, when this is the list of it.
    pub looks: Vec<Look>,
}

/// The diff draws files only, so a section's title is one too, under a name no file has.
const HEAD: &str = "/section";
const ROLL: &str = "/boilerplate";
const LOOKS: &str = "/first";

impl Item {
    #[must_use]
    pub fn heading(task: &str, head: Head) -> Self {
        Self {
            head: Some(head),
            ..Self::line(task, HEAD)
        }
    }

    #[must_use]
    pub fn boilerplate(task: &str, roll: Roll) -> Self {
        Self {
            roll: Some(roll),
            ..Self::line(task, ROLL)
        }
    }

    #[must_use]
    pub fn first(task: &str, looks: Vec<Look>) -> Self {
        Self {
            looks,
            ..Self::line(task, LOOKS)
        }
    }

    fn line(task: &str, path: &str) -> Self {
        Self {
            task: task.to_owned(),
            file: ChangedFile {
                path: path.to_owned(),
                ..ChangedFile::default()
            },
            text: None,
            cut: false,
            head: None,
            roll: None,
            rolled: false,
            looks: Vec::new(),
        }
    }

    /// Whether it is a file, not a line about some.
    #[must_use]
    pub const fn is_file(&self) -> bool {
        self.head.is_none() && self.roll.is_none() && self.looks.is_empty()
    }

    #[must_use]
    pub fn key(&self) -> String {
        key(&self.task, &self.file.path)
    }

    /// The change in one word, for whoever read it.
    #[must_use]
    pub fn mark(&self) -> String {
        ticks::mark(&self.file, self.text.as_deref())
    }

    /// What the diff parses: the lines of the patch under this item's own name. A file without
    /// lines to show is there by its name alone.
    #[must_use]
    pub fn diff(&self) -> String {
        let name = self.key();
        let hunks = self.text.as_deref().and_then(hunks);
        let Some(hunks) = hunks else {
            return self.name_only();
        };
        let (mut old, mut new) = (format!("a/{name}"), format!("b/{name}"));
        match self.file.status {
            FileStatus::Added | FileStatus::Untracked => old = "/dev/null".into(),
            FileStatus::Deleted => new = "/dev/null".into(),
            _ => {}
        }
        format!("--- {old}\n+++ {new}\n{hunks}")
    }

    /// The file without its lines.
    #[must_use]
    pub fn name_only(&self) -> String {
        let name = self.key();
        format!(
            "diff --git a/{name} b/{name}\nsimilarity index 100%\nrename from {name}\nrename to {name}\n"
        )
    }
}

/// The patch from its first `@@` line on, when a line follows it.
fn hunks(patch: &str) -> Option<&str> {
    let at = if patch.starts_with("@@ ") {
        0
    } else {
        patch.find("\n@@ ")? + 1
    };
    let hunks = patch.get(at..)?;
    (hunks.lines().count() > 1).then_some(hunks)
}

#[must_use]
pub fn key(task: &str, path: &str) -> String {
    // A line break would end the patch's header line.
    format!("{task}/{path}").replace(['\n', '\t', '\r'], " ")
}

/// The lines picked on the page, under the file's own path.
#[cfg(any(target_os = "macos", captain_desktop_linux))]
#[must_use]
pub fn plain_range(range: &DiffLineRange, path: &str) -> DiffLineRange {
    DiffLineRange::new(path.to_owned(), range.side(), range.start(), range.end())
        .with_end_side(range.end_side())
}

/// How much of a file changed, as the row of five squares beside its counts: green, then red.
#[must_use]
pub fn squares(added: u64, removed: u64) -> (usize, usize) {
    let all = added + removed;
    if all == 0 {
        return (0, 0);
    }
    if all <= 5 {
        let n = |x: u64| usize::try_from(x).unwrap_or(5);
        return (n(added), n(removed));
    }
    let part = |x: u64| usize::try_from((x * 5 + all / 2) / all).unwrap_or(5);
    let green = part(added).clamp(usize::from(added > 0), 5 - usize::from(removed > 0));
    (green, 5 - green)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(status: FileStatus, text: Option<&str>) -> Item {
        Item {
            task: "t_1".into(),
            file: ChangedFile {
                path: "src/a b.rs".into(),
                status,
                ..ChangedFile::default()
            },
            text: text.map(Into::into),
            cut: false,
            head: None,
            roll: None,
            rolled: false,
            looks: Vec::new(),
        }
    }

    #[test]
    fn a_file_goes_in_under_its_tasks_name() {
        let patch = "diff --git a/src/a b.rs b/src/a b.rs\nindex 1..2\n--- a/src/a b.rs\n+++ b/src/a b.rs\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(
            item(FileStatus::Modified, Some(patch)).diff(),
            "--- a/t_1/src/a b.rs\n+++ b/t_1/src/a b.rs\n@@ -1 +1 @@\n-a\n+b\n"
        );
        let new = item(FileStatus::Added, Some("@@ -0,0 +1 @@\n+b\n")).diff();
        assert!(new.starts_with("--- /dev/null\n+++ b/t_1/"), "{new}");
        for without in [None, Some(""), Some("--- a/x\n+++ b/x\n@@ -1 +1 @@\n")] {
            let d = item(FileStatus::Modified, without).diff();
            assert!(d.starts_with("diff --git") && !d.contains("@@"), "{d}");
        }
    }

    #[test]
    fn five_squares_show_the_share_of_each() {
        assert_eq!(squares(0, 0), (0, 0));
        assert_eq!(squares(2, 1), (2, 1));
        assert_eq!(squares(100, 0), (5, 0));
        assert_eq!(squares(100, 1), (4, 1), "a little red is still seen");
        assert_eq!(squares(1, 100), (1, 4));
        assert_eq!(squares(30, 30), (3, 2));
    }
}
