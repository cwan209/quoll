//! What is new in a diagram that Quoll drew again after the person's notes (Luke 12/31): the parts
//! whose words the old one does not have. They are written into the diagram's text as a Mermaid
//! comment, so that whoever draws the text marks them.

use super::drawing::{Drawing, What};
use super::spots::{self, Area, Spot};
use super::{compound, erd_layout, sequence_layout};

const MARK: &str = "%% changed ";
/// Any size does: only the names are wanted.
const SIZE: (f32, f32) = (80., 30.);

/// `text` with the changes marked in each of its diagrams that is one of `old` drawn again.
#[must_use]
pub fn mark(text: &str, old: &[&str]) -> String {
    let old: Vec<Vec<Spot>> = old.iter().filter_map(|src| parts_of(src)).collect();
    let mut out = String::new();
    let mut done = 0;
    for (at, src) in blocks(text) {
        let Some(new) = parts_of(src) else { continue };
        // Nothing in common: another diagram.
        let best = old
            .iter()
            .map(|o| (o, shared(o, &new)))
            .filter(|(_, same)| *same > 0)
            .max_by_key(|(_, same)| *same);
        let changes = best.map(|(o, _)| changes(o, &new)).unwrap_or_default();
        let Ok(names) = serde_json::to_string(&changes) else {
            continue;
        };
        if !changes.is_empty() {
            out.push_str(&text[done..at]);
            out.push_str(MARK);
            out.push_str(&names);
            out.push('\n');
            done = at;
        }
    }
    out.push_str(&text[done..]);
    out
}

/// What `open` became in `text`, whose changes are marked ([`mark`]). None: `open` is not one of
/// `old`, or is not drawn again there.
#[must_use]
pub fn successor(open: &Drawing, text: &str, old: &[&str]) -> Option<Drawing> {
    let open = parts(open);
    let is_it = |o: &Vec<Spot>| o.len() == open.len() && shared(o, &open) == open.len();
    let old: Vec<Vec<Spot>> = old.iter().filter_map(|src| parts_of(src)).collect();
    if !old.iter().any(is_it) {
        return None;
    }
    let mut best = None;
    for (_, src) in blocks(text) {
        let Some(new) = Drawing::read(src) else {
            continue;
        };
        let spots = parts(&new);
        let same = shared(&open, &spots);
        // With several in one answer, each goes to the old one it is most like.
        let other = old.iter().any(|o| !is_it(o) && shared(o, &spots) > same);
        if same > 0 && !other && best.as_ref().is_none_or(|(most, _)| same > *most) {
            best = Some((same, new));
        }
    }
    best.map(|(_, new)| new)
}

/// The names a diagram's text marks as changed.
#[must_use]
pub fn changed(src: &str) -> Vec<String> {
    let names = src.lines().find_map(|l| l.trim().strip_prefix(MARK));
    names
        .and_then(|n| serde_json::from_str(n).ok())
        .unwrap_or_default()
}

/// A diagram's text without the mark, as Quoll wrote it.
#[must_use]
pub fn plain(src: &str) -> String {
    let lines = src.split_inclusive('\n');
    lines
        .filter(|l| !l.trim_start().starts_with(MARK))
        .collect()
}

/// The Mermaid blocks of a message: where the text of each starts, and the text.
#[must_use]
pub fn blocks(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut open: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let said = line.trim();
        match open {
            Some(start) if said == "```" => {
                found.push((start, &text[start..at]));
                open = None;
            }
            None if said.eq_ignore_ascii_case("```mermaid") => open = Some(at + line.len()),
            _ => {}
        }
        at += line.len();
    }
    found
}

fn has(old: &[Spot], spot: &Spot) -> bool {
    old.iter().any(|o| o.what == spot.what)
}

/// How many parts of `new` the old one has too.
fn shared(old: &[Spot], new: &[Spot]) -> usize {
    new.iter().filter(|s| has(old, s)).count()
}

fn changes(old: &[Spot], new: &[Spot]) -> Vec<String> {
    let is_line = |s: &&Spot| matches!(s.area, Area::Line(..));
    let new: Vec<&Spot> = new.iter().filter(|s| !has(old, s)).collect();
    let boxes: Vec<&str> = (new.iter().filter(|s| !is_line(s)))
        .map(|s| s.what.as_str())
        .collect();
    // A line to a box that is new itself says nothing more.
    let told = |s: &&&Spot| {
        !is_line(s)
            || !boxes.iter().any(|b| {
                let (from, to) = (format!("{b} → "), format!(" → {b}"));
                let after = s.what.split_once(&to).map(|(_, rest)| rest);
                s.what.starts_with(&from)
                    || after.is_some_and(|r| r.is_empty() || r.starts_with(['（', '，', ' ', ',']))
            })
    };
    new.iter().filter(told).map(|s| s.what.clone()).collect()
}

fn parts_of(src: &str) -> Option<Vec<Spot>> {
    Drawing::read(src).map(|d| parts(&d))
}

fn parts(drawing: &Drawing) -> Vec<Spot> {
    match &drawing.what {
        What::Flow(g) => {
            let labels: Vec<_> = (g.edges.iter())
                .map(|e| e.label.as_ref().map(|_| SIZE))
                .collect();
            let placed = compound::layout(g, &vec![SIZE; g.nodes.len()], &labels);
            spots::flow(g, &placed)
        }
        What::Sequence(s) => spots::sequence(s, &sequence_layout::layout(s, &|_| SIZE.0)),
        What::Erd(e) => {
            let sizes = vec![SIZE; e.tables.len()];
            let labels: Vec<_> = (e.relations.iter())
                .map(|r| r.label.as_ref().map(|_| SIZE))
                .collect();
            let placed = erd_layout::layout(e, e.across(), &sizes, &labels);
            let rows: Vec<Vec<_>> = (e.tables.iter().zip(&placed.nodes))
                .map(|(t, r)| vec![*r; t.fields.len()])
                .collect();
            spots::erd(e, &placed, &rows)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "graph TD\nA[借书] -->|两周后| B[还书]\nB --> C[上架]\n";

    fn marked(new: &str) -> Vec<String> {
        let text = format!("改好了：\n\n```mermaid\n{new}```\n\n看看");
        let out = mark(&text, &[OLD]);
        assert_eq!(
            out.lines()
                .filter(|l| !l.starts_with(MARK))
                .collect::<Vec<_>>(),
            text.lines().collect::<Vec<_>>()
        );
        let all = blocks(&out);
        assert_eq!(all.len(), 1);
        assert!(Drawing::read(all[0].1).is_some());
        changed(all[0].1)
    }

    #[test]
    fn what_the_old_one_lacks_is_marked() {
        assert!(marked(OLD).is_empty());
        // Other ids, the same words.
        assert!(marked("graph LR\nx[借书] -->|两周后| y[还书]\ny --> z[上架]\n").is_empty());
        assert_eq!(
            marked("graph TD\nA[借书] -->|一周后| B[还书]\nB --> C[上架]\n"),
            ["借书 → 还书（一周后）"]
        );
        // A new box, not the lines to it.
        assert_eq!(
            marked("graph TD\nA[借书] -->|两周后| B[还书]\nB --> D[检查] --> C[上架]\n"),
            ["检查"]
        );
        assert!(marked("graph TD\nX[别的] --> Y[图]\n").is_empty());
    }

    #[test]
    fn the_open_diagram_is_told_from_the_others() {
        let open = Drawing::read(OLD).unwrap();
        let other = "graph TD\nX[问] --> Y[答]\n";
        // A part taken away: nothing is marked, and it is another picture all the same.
        let new = "graph TD\nA[借书] -->|两周后| B[还书]\n";
        let text = format!("```mermaid\n{other}```\n\n```mermaid\n{new}```");
        let found = successor(&open, &text, &[other, OLD]).unwrap();
        assert_eq!(parts(&found).len(), 3);
        assert!(successor(&open, &text, &[other]).is_none());
        assert!(successor(&open, &format!("```mermaid\n{other}```"), &[OLD]).is_none());
    }

    #[test]
    fn a_data_model_marks_the_new_field() {
        let old = "erDiagram\n  book {\n    int id PK\n  }\n";
        let new = "erDiagram\n  book {\n    int id PK\n    int copies\n  }\n";
        let out = mark(&format!("```mermaid\n{new}```"), &[OLD, old]);
        assert_eq!(changed(blocks(&out)[0].1), ["book.copies"]);
    }

    #[test]
    fn an_unclosed_block_is_none() {
        assert!(blocks("```mermaid\ngraph TD\na-->b").is_empty());
        assert!(blocks("```rust\nlet a = 1;\n```").is_empty());
    }
}
