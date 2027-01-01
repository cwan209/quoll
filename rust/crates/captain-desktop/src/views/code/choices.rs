//! 先看几处: what the agents decided that the person never said (Luke 1/1), to be read before the rest
//! of the change. Which file of the page each one is in, and at what line by now. No GPUI here.

use serde::Deserialize;

use super::place::lines;
use super::review::Side;
use super::stack::Item;

/// One of them, as `code.diff` has it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    pub task_id: String,
    pub path: String,
    pub line: u32,
    /// The line's text when it was named: lines move when other work is merged.
    pub text: String,
    pub what: String,
    pub instead: String,
}

/// One of them on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// From 1, in the list's order.
    pub n: usize,
    /// Whose section it is in.
    pub task: String,
    pub path: String,
    /// `None`: the line is gone, or the file is too long to have come with the others.
    pub line: Option<u32>,
    pub what: String,
    pub instead: String,
}

/// The choices by section, and in each as its agent gave them: the likeliest to be wrong first. One whose file is not there any more was
/// taken back since.
#[must_use]
pub fn looks(items: &[Item], choices: &[Choice]) -> Vec<Look> {
    let mut out: Vec<(usize, Look)> = choices
        .iter()
        .filter_map(|c| {
            let there = |i: &Item| i.is_file() && i.file.path == c.path;
            // By folder, or from deeper down: where that file was changed last.
            let at = items
                .iter()
                .rposition(|i| there(i) && i.task == c.task_id)
                .or_else(|| items.iter().rposition(there))?;
            let item = items.get(at)?;
            let line = item.text.as_deref().and_then(|t| now(t, c));
            let look = Look {
                n: 0,
                task: item.task.clone(),
                path: c.path.clone(),
                line,
                what: c.what.clone(),
                instead: c.instead.clone(),
            };
            let section = items.iter().position(|i| i.task == item.task)?;
            Some((section, look))
        })
        .collect();
    out.sort_by_key(|(section, _)| *section);
    (out.into_iter().enumerate())
        .map(|(i, (_, l))| Look { n: i + 1, ..l })
        .collect()
}

/// The line with the same text nearest to where it was.
fn now(patch: &str, c: &Choice) -> Option<u32> {
    lines(patch, Side::New)
        .into_iter()
        .filter(|(_, text)| text.trim() == c.text)
        .map(|(n, _)| n)
        .min_by_key(|n| n.abs_diff(c.line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_found_where_its_line_is_now_by_section_in_its_agents_order() {
        let item = |task: &str, path: &str, text: &str| {
            let mut i = Item::boilerplate(task, super::super::boilerplate::Roll::default());
            i.roll = None;
            i.file.path = path.into();
            i.text = Some(text.into());
            i
        };
        let a = "@@ -1,2 +1,4 @@\n+new\n+  LIMIT = 50\n x\n LIMIT = 50\n";
        let items = [
            item("t_1", "a", a),
            item("t_2", "b", a),
            item("t_2", "a", a),
        ];
        let choice = |task: &str, path: &str, line, text: &str| Choice {
            task_id: task.into(),
            path: path.into(),
            line,
            text: text.into(),
            ..Choice::default()
        };
        let got = looks(
            &items,
            &[
                choice("t_9", "a", 1, "LIMIT = 50"),
                choice("t_2", "b", 9, "changed since"),
                choice("t_1", "a", 4, "LIMIT = 50"),
                choice("t_1", "gone", 1, "x"),
            ],
        );
        let got: Vec<_> = got
            .iter()
            .map(|l| (l.n, l.task.as_str(), l.path.as_str(), l.line))
            .collect();
        assert_eq!(
            got,
            [
                (1, "t_1", "a", Some(4)),
                (2, "t_2", "a", Some(2)),
                (3, "t_2", "b", None)
            ]
        );
    }
}
