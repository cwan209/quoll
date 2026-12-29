//! What differs between two states of a file of a PR, without the long rest: five lines were mended in
//! a PR of 90, the whole of it twice was too much to read, and a card asked for what they had said (real
//! Claude, 12/29).

/// Lines shown around a change.
const AROUND: usize = 3;
/// Two texts longer than this, once their equal ends are off, are told whole.
const MOST_LINES: usize = 1500;

const LEFT_OUT: &str = "[… the same before and now]";

/// Which lines of `a` and of `b` are in both, in the same order.
fn in_both(a: &[&str], b: &[&str]) -> (Vec<bool>, Vec<bool>) {
    let width = b.len() + 1;
    let mut best = vec![0_u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * width + j] = if a[i] == b[j] {
                best[(i + 1) * width + j + 1] + 1
            } else {
                best[(i + 1) * width + j].max(best[i * width + j + 1])
            };
        }
    }
    let (mut in_a, mut in_b) = (vec![false; a.len()], vec![false; b.len()]);
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            (in_a[i], in_b[j]) = (true, true);
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    (in_a, in_b)
}

/// The two texts, each without the lines that stand in both and far from every change.
pub(super) fn excerpt(before: &str, now: &str) -> (String, String) {
    let (a, b): (Vec<&str>, Vec<&str>) = (before.lines().collect(), now.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (rest_a, rest_b) = (&a[head..], &b[head..]);
    let tail = (rest_a.iter().rev().zip(rest_b.iter().rev()))
        .take_while(|(x, y)| x == y)
        .count();
    let (mid_a, mid_b) = (
        &rest_a[..rest_a.len() - tail],
        &rest_b[..rest_b.len() - tail],
    );
    if mid_a.len().max(mid_b.len()) > MOST_LINES {
        return (before.to_owned(), now.to_owned());
    }
    let (in_a, in_b) = in_both(mid_a, mid_b);
    // Each step: the line before, the line now, one of them missing where they differ.
    let mut steps: Vec<(Option<&str>, Option<&str>)> = Vec::new();
    steps.extend(a[..head].iter().map(|l| (Some(*l), Some(*l))));
    let (mut i, mut j) = (0, 0);
    while i < mid_a.len() || j < mid_b.len() {
        if i < mid_a.len() && !in_a[i] {
            steps.push((Some(mid_a[i]), None));
            i += 1;
        } else if j < mid_b.len() && !in_b[j] {
            steps.push((None, Some(mid_b[j])));
            j += 1;
        } else {
            steps.push((Some(mid_a[i]), Some(mid_b[j])));
            (i, j) = (i + 1, j + 1);
        }
    }
    steps.extend(a[a.len() - tail..].iter().map(|l| (Some(*l), Some(*l))));
    let mut near = vec![false; steps.len()];
    for (at, _) in (steps.iter().enumerate()).filter(|(_, s)| s.0.is_none() || s.1.is_none()) {
        let to = (at + AROUND + 1).min(steps.len());
        near[at.saturating_sub(AROUND)..to].fill(true);
    }
    let (mut old, mut new) = (Vec::new(), Vec::new());
    let mut skipping = false;
    for (step, shown) in steps.iter().zip(near) {
        if shown {
            old.extend(step.0);
            new.extend(step.1);
        } else if !skipping {
            old.push(LEFT_OUT);
            new.push(LEFT_OUT);
        }
        skipping = !shown;
    }
    (old.join("\n"), new.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(change: &[(usize, &str)]) -> String {
        let line = |n: usize| {
            let new = change.iter().find(|(at, _)| *at == n);
            new.map_or_else(|| format!("+line {n}"), |(_, t)| (*t).to_owned())
        };
        (1..=90).map(line).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_long_file_is_told_by_what_changed_in_it() {
        let (old, new) = excerpt(&long(&[]), &long(&[(20, "+Full"), (70, "+Full.")]));
        let want = |a: &str, b: &str| {
            [
                LEFT_OUT, "+line 17", "+line 18", "+line 19", a, "+line 21", "+line 22",
                "+line 23", LEFT_OUT, "+line 67", "+line 68", "+line 69", b, "+line 71",
                "+line 72", "+line 73", LEFT_OUT,
            ]
            .join("\n")
        };
        assert_eq!(old, want("+line 20", "+line 70"));
        assert_eq!(new, want("+Full", "+Full."));
    }

    #[test]
    fn nothing_that_changed_is_left_out() {
        let marks = |t: &str| t.matches("NEW").count();
        for at in 1..=90 {
            let one = long(&[(at, "+NEW")]);
            assert_eq!(marks(&excerpt(&long(&[]), &one).1), 1, "{at}");
            assert_eq!(marks(&excerpt(&one, &long(&[])).0), 1, "{at}");
            let more = format!("{one}\n+NEW\n+NEW");
            assert_eq!(marks(&excerpt(&long(&[]), &more).1), 3, "{at}");
        }
        // A line that moved is shown at both places.
        let moved = long(&[(10, "+line 80"), (80, "+line 10")]);
        let (old, new) = excerpt(&long(&[]), &moved);
        for t in [old, new] {
            assert!(t.contains("+line 10") && t.contains("+line 80"), "{t}");
        }
    }

    #[test]
    fn a_short_file_and_a_very_long_change_are_told_whole() {
        let whole = |a: &str, b: &str| assert_eq!(excerpt(a, b), (a.to_owned(), b.to_owned()));
        whole("@@ Bell\n+Office.", "@@ Bell\n+Hall.");
        whole("(not in the PR)", "+a\n+b");
        let many = |t: &str| vec![t; MOST_LINES + 1].join("\n");
        whole(&many("a"), &many("b"));
    }
}
