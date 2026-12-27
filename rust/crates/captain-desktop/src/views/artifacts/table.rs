//! A CSV file as a Markdown table: its raw lines are for programs, the shelf is read by a person.

use std::fmt::Write as _;

use crate::tf;

/// Every cell is drawn, in sight or not.
const MOST_CELLS: usize = 2000;

/// `text` as a table, or none when it does not look like one.
pub fn markdown(text: &str, separator: char) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = rows(text, separator)?;
    rows.retain(|r| r.iter().any(|cell| !cell.is_empty()));
    let wide = rows.iter().map(Vec::len).max().filter(|w| *w > 1)?;
    let all = rows.len();
    rows.truncate((MOST_CELLS / wide).max(2));
    let mut out = String::new();
    for (n, row) in rows.iter().enumerate() {
        for i in 0..wide {
            out.push_str("| ");
            escape(row.get(i).map_or("", String::as_str), &mut out);
            out.push(' ');
        }
        out.push_str("|\n");
        if n == 0 {
            out.push_str(&"|---".repeat(wide));
            out.push_str("|\n");
        }
    }
    let left = all - rows.len();
    if left > 0 {
        let more = tf!(
            "还有 {left} 行，打开文件看。",
            "{left} more rows; open the file to see them."
        );
        let _ = write!(out, "\n{more}\n");
    }
    Some(out)
}

/// The cells of each line. A quoted one may hold the separator, a line break and a doubled quote.
/// None when a quote is never closed: then it is some other text.
fn rows(text: &str, separator: char) -> Option<Vec<Vec<String>>> {
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if quoted => cell.push(c),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c if c == separator => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if quoted {
        return None;
    }
    row.push(cell);
    rows.push(row);
    Some(rows)
}

/// A cell is words, whatever Markdown would make of them.
fn escape(cell: &str, out: &mut String) {
    for c in cell.trim().chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_hold_what_would_end_a_cell() {
        let table = markdown(
            "name,note\n\"Li, Na\",\"says \"\"hi\"\"\nand|goes\"\n\nx\n",
            ',',
        );
        let want =
            "| name | note |\n|---|---|\n| Li\\, Na | says \\\"hi\\\" and\\|goes |\n| x |  |\n";
        assert_eq!(table.as_deref(), Some(want));
        assert!(
            markdown("a\tb\r\n1\t2", '\t')
                .unwrap()
                .ends_with("| 1 | 2 |\n")
        );
    }

    #[test]
    fn what_is_no_table_stays_text_and_a_long_one_is_cut() {
        assert_eq!(markdown("one column\nonly", ','), None);
        assert_eq!(markdown("a,\"b\nc", ','), None);
        assert_eq!(markdown("", ','), None);
        let long = markdown(&"a,b\n".repeat(1500), ',').unwrap();
        assert_eq!(long.lines().filter(|l| l.starts_with("| a")).count(), 1000);
        assert!(long.contains("500"));
    }
}
