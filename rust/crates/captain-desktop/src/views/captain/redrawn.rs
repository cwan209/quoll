//! A diagram Quoll drew again after the person's notes shows what is new in it (Luke 12/31: they
//! should not have to compare the two themselves).

use std::borrow::Cow;

use super::chat::{Line, Who};
use crate::ui::diagram::{Drawing, notes, redrawn};

/// The text to show for a message of Quoll's that comes after `before`.
#[must_use]
pub fn shown<'a, 'b>(
    before: impl DoubleEndedIterator<Item = &'b Line>,
    line: &'a Line,
) -> Cow<'a, str> {
    let old = noted_on(before, line);
    if old.is_empty() {
        return Cow::Borrowed(line.text.as_str());
    }
    Cow::Owned(redrawn::mark(&line.text, &old))
}

/// What a diagram that is open beside the chat became in a message that comes after `before`.
#[must_use]
pub fn successor<'b>(
    open: &Drawing,
    before: impl DoubleEndedIterator<Item = &'b Line>,
    line: &Line,
) -> Option<Drawing> {
    let old = noted_on(before, line);
    redrawn::successor(open, &redrawn::mark(&line.text, &old), &old)
}

/// The diagrams with notes that `line` answers.
fn noted_on<'b>(before: impl DoubleEndedIterator<Item = &'b Line>, line: &Line) -> Vec<&'b str> {
    if line.who != Who::Captain || redrawn::blocks(&line.text).is_empty() {
        return Vec::new();
    }
    // Only the answer to the notes: later ones are compared by nobody.
    let mut before = before.rev().skip_while(|l| l.who != Who::You);
    let noted = before.next().map(|l| notes::noted(&l.text));
    let mut noted = noted.unwrap_or_default();
    let mut old = Vec::new();
    for l in before.filter(|l| l.who == Who::Captain) {
        if noted.is_empty() {
            break;
        }
        for (_, src) in redrawn::blocks(&l.text).into_iter().rev() {
            let about = Drawing::read(src).map(|d| d.about());
            if let Some(i) = noted.iter().position(|n| Some(n) == about.as_ref()) {
                noted.remove(i);
                old.push(src);
            }
        }
    }
    old
}

#[cfg(test)]
mod tests {
    use super::super::chat::Sent;
    use super::*;

    fn line(who: Who, text: &str) -> Line {
        Line {
            id: String::new(),
            who,
            text: text.to_owned(),
            at: None,
            sent: Sent::Plain,
            turn: String::new(),
        }
    }

    #[test]
    fn only_the_answer_to_notes_is_compared() {
        let chart = |last: &str| format!("```mermaid\ngraph TD\nA[借书] --> B[{last}]\n```");
        let notes = "图上批注，流程图「借书」：\n1. **还书**：提醒一句";
        let mut all = vec![
            line(Who::Captain, &chart("还书")),
            line(Who::You, &format!("> Quoll: 图\n\n{notes}\n\n其他不变")),
            line(Who::Captain, "我改一下"),
        ];
        let new = line(Who::Captain, &chart("提醒还书"));
        let text = shown(all.iter(), &new).into_owned();
        assert!(text.contains("%% changed [\"提醒还书\"]\n"), "{text}");
        assert_eq!(shown(all[..1].iter(), &new), new.text);
        all.push(line(Who::You, "好"));
        assert_eq!(shown(all.iter(), &new), new.text);
    }
}
