//! The changed files by the subtask that changed them (Luke 12/31, picture 2 of the code page): what
//! each subtask did, one after the other. No GPUI here.

use super::model::{ChangedFile, DiffResult};
use crate::ui::tone::Tone;
use crate::views::task::prs::Shape;

/// The files of one subtask, or those no subtask is known to have changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub task: String,
    /// Whose diff the files and their patches are from: the main task's until the subtask's is here.
    pub from: String,
    pub files: Vec<ChangedFile>,
}

/// What stands over a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub title: String,
    pub pr: Option<Pr>,
    /// What the subtask did, in its agent's own first sentence.
    pub said: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pr {
    /// `#214`
    pub number: String,
    pub url: String,
    pub shape: Shape,
    pub colour: Tone,
}

/// The diff `d` of `task` by subtask, in the order of `children`, and last what none of them
/// changed. A file that two changed stands under both, each time with that one's own change.
/// Nothing when that would be a single section: it is the plain list then.
#[must_use]
pub fn sections<'a>(
    task: &str,
    d: &DiffResult,
    children: &[String],
    own: &dyn Fn(&str) -> Option<&'a DiffResult>,
) -> Vec<Section> {
    let mut out = Vec::new();
    for child in children {
        let theirs = |f: &&ChangedFile| f.tasks.contains(child);
        if !d.files.iter().any(|f| theirs(&f)) {
            continue;
        }
        let read = own(child).filter(|d| !d.files.is_empty());
        out.push(Section {
            task: child.clone(),
            from: if read.is_some() { child } else { task }.to_owned(),
            files: read.map_or_else(
                || d.files.iter().filter(theirs).cloned().collect(),
                |d| d.files.clone(),
            ),
        });
    }
    let nobodys = |f: &&ChangedFile| !f.tasks.iter().any(|t| children.contains(t));
    let rest: Vec<ChangedFile> = d.files.iter().filter(nobodys).cloned().collect();
    if !rest.is_empty() {
        out.push(Section {
            task: task.to_owned(),
            from: task.to_owned(),
            files: rest,
        });
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

/// The most of a sentence that fits beside a title.
const SAID_MAX: usize = 120;

/// The first sentence of an agent's closing words, without its Markdown.
#[must_use]
pub fn first_sentence(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| {
        !l.is_empty() && !l.starts_with(['#', '|', '`', '<', '-', '*']) || l.starts_with("**")
    })?;
    let line = line.replace(['*', '`'], "");
    let mut end = line.len();
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        let stops = match c {
            '。' | '！' => true,
            // `v1.2` and `a.rs` go on.
            '.' | '!' => next.is_none_or(char::is_whitespace),
            _ => false,
        };
        if stops {
            end = i;
            break;
        }
    }
    let said = line[..end].trim().trim_end_matches(['：', ':']);
    let short: String = said.chars().take(SAID_MAX).collect();
    let cut = short.len() < said.len();
    (!short.is_empty()).then(|| if cut { format!("{short}…") } else { short })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, tasks: &[&str]) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            tasks: tasks.iter().map(|t| (*t).to_owned()).collect(),
            ..ChangedFile::default()
        }
    }

    fn drawn(list: &[Section]) -> Vec<String> {
        list.iter()
            .map(|s| {
                let files: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
                format!("{} ({}): {}", s.task, s.from, files.join(" "))
            })
            .collect()
    }

    #[test]
    fn each_subtask_has_its_files_and_what_is_left_comes_last() {
        let diff = |files| DiffResult {
            files,
            ..DiffResult::default()
        };
        let d = diff(vec![
            file("a", &["t_1", "t_2"]),
            file("b", &["t_2"]),
            file("c", &[]),
        ]);
        let one = diff(vec![file("a", &[]), file("undone_later", &[])]);
        let own = |id: &str| (id == "t_1").then_some(&one);
        let kids: Vec<String> = ["t_1", "t_2", "t_3"].map(Into::into).into();
        assert_eq!(
            drawn(&sections("t", &d, &kids, &own)),
            ["t_1 (t_1): a undone_later", "t_2 (t): a b", "t (t): c"]
        );
        // Nothing to tell apart.
        assert!(sections("t", &d, &[], &own).is_empty());
        let d = diff(vec![file("b", &["t_2"])]);
        assert!(sections("t", &d, &kids, &own).is_empty());
    }

    #[test]
    fn the_first_sentence_is_said_plainly() {
        for (text, said) in [
            (
                "勾了「记住我」就保持 7 天。常用的人自动续期。",
                "勾了「记住我」就保持 7 天",
            ),
            (
                "## Done\n\n**Login** stays for 7 days in `a.rs` v1.2. More.",
                "Login stays for 7 days in a.rs v1.2",
            ),
            ("改了这些：\n- a", "改了这些"),
        ] {
            assert_eq!(first_sentence(text).as_deref(), Some(said));
        }
        assert_eq!(first_sentence("\n## Only a title\n- a"), None);
        assert!(first_sentence(&"长".repeat(300)).is_some_and(|s| s.ends_with('…')));
    }
}
