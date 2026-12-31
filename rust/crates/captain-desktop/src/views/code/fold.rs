//! What of a patch the diff folds away. A patch comes with its whole file, so the lines nobody
//! changed are there to unfold; the diff shows only [`AROUND`] of them beside a change. No GPUI
//! here.

use super::editor_line::first_line;
use super::review::Side;
use crate::views::task::editor::first_changed_line;

/// Unchanged lines shown before and after a change.
pub const AROUND: usize = 3;

/// The lines of a hunk: old and new number of each, and whether it changed.
fn rows(patch: &str) -> Vec<(u32, u32, bool)> {
    let mut at = None;
    let mut out = Vec::new();
    for l in patch.lines() {
        if let Some(header) = l.strip_prefix("@@ ") {
            at = super::editor_line::hunk_starts(header);
            continue;
        }
        let Some((old, new)) = at.as_mut() else {
            continue;
        };
        let sign = l.chars().next();
        if !matches!(sign, Some(' ' | '+' | '-')) {
            continue;
        }
        out.push((*old, *new, sign != Some(' ')));
        *old += u32::from(sign != Some('+'));
        *new += u32::from(sign != Some('-'));
    }
    out
}

/// Whether the patch is one piece from the file's first line on: its `@@` line says nothing then.
#[must_use]
pub fn one_piece(patch: &str) -> bool {
    let hunks = patch.lines().filter(|l| l.starts_with("@@ ")).count();
    hunks == 1 && first_line(patch) <= 1
}

/// The first line of the new file on screen before anyone unfolds or scrolls.
#[must_use]
pub fn first_shown(patch: &str) -> u32 {
    let start = first_line(patch);
    let around = u32::try_from(AROUND).unwrap_or_default();
    first_changed_line(patch).map_or(start, |n| n.saturating_sub(around).max(start))
}

/// Which of `lines` nobody sees until they are unfolded.
#[must_use]
pub fn folded(patch: &str, lines: &[(Side, u32)]) -> Vec<(Side, u32)> {
    if lines.is_empty() {
        return Vec::new();
    }
    let rows = rows(patch);
    let hidden = |i: usize| {
        let near = &rows[i.saturating_sub(AROUND)..rows.len().min(i + AROUND + 1)];
        !near.iter().any(|r| r.2)
    };
    let mut out = lines.to_vec();
    out.retain(|(side, n)| {
        let at = rows.iter().position(|(old, new, changed)| match side {
            Side::Old => !changed && old == n,
            Side::New => !changed && new == n,
        });
        at.is_some_and(hidden)
    });
    out
}

/// A line of each stretch that is folded away, to unfold them by.
#[must_use]
pub fn hidden_runs(patch: &str) -> Vec<(Side, u32)> {
    let rows = rows(patch);
    let changes: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].2).collect();
    let mut out = Vec::new();
    // Between two changes, over the first and under the last.
    let mut from = 0;
    for to in changes.iter().map(|&i| Some(i)).chain([None]) {
        let end = to.map_or(rows.len(), |i| i.saturating_sub(AROUND));
        let start = if from == 0 { 0 } else { from + AROUND };
        if end > start {
            out.push((Side::New, rows[start].1));
        }
        from = to.map_or(rows.len(), |i| i + 1);
    }
    out
}

/// Whether there is anything to unfold.
#[must_use]
pub fn folds(patch: &str) -> bool {
    // Two lines on end: the diff leaves a single one in place.
    let mut quiet = 0;
    let mut seen_change = false;
    for (.., changed) in rows(patch) {
        if changed {
            seen_change = true;
            quiet = 0;
            continue;
        }
        quiet += 1;
        let before_first = quiet > AROUND + 1 && !seen_change;
        if before_first || quiet > 2 * AROUND + 1 {
            return true;
        }
    }
    seen_change && quiet > AROUND + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of `n` lines with line `at` changed.
    fn whole(n: u32, at: u32) -> String {
        use std::fmt::Write as _;
        let mut out = format!("--- a/f\n+++ b/f\n@@ -1,{n} +1,{n} @@\n");
        for l in 1..=n {
            let _ = if l == at {
                writeln!(out, "-old\n+new")
            } else {
                writeln!(out, " line {l}")
            };
        }
        out
    }

    #[test]
    fn a_whole_file_is_one_piece_and_starts_a_little_over_its_first_change() {
        let p = whole(40, 20);
        assert!(one_piece(&p) && folds(&p));
        assert_eq!(first_shown(&p), 17);
        assert_eq!(first_shown(&whole(40, 2)), 1);
        let usual = "@@ -17,7 +17,7 @@\n a\n a\n a\n-b\n+c\n a\n a\n a\n";
        assert!(!one_piece(usual) && !folds(usual));
        assert_eq!(first_shown(usual), 17);
        assert!(!folds(&whole(7, 4)));
        assert!(!folds("@@ -0,0 +1,2 @@\n+a\n+b\n"));
    }

    #[test]
    fn each_folded_stretch_is_named_once() {
        let runs = |p: &str| hidden_runs(p).into_iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(runs(&whole(40, 20)), vec![1, 24]);
        assert_eq!(runs(&whole(40, 2)), vec![6]);
        assert_eq!(runs(&whole(7, 4)), Vec::<u32>::new());
        // The first line itself changed: nothing is over it.
        assert_eq!(runs(&whole(40, 1)), vec![5]);
    }

    #[test]
    fn only_lines_away_from_a_change_are_folded() {
        let p = whole(40, 20);
        let ask = [16, 17, 20, 23, 24].map(|n| (Side::New, n));
        assert_eq!(folded(&p, &ask), vec![(Side::New, 16), (Side::New, 24)]);
        assert_eq!(folded(&p, &[(Side::Old, 1)]), vec![(Side::Old, 1)]);
        assert!(folded(&p, &[(Side::New, 99)]).is_empty(), "not in it");
    }
}
