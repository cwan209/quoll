//! The one line of a finding's chart, in shares of its box: platform-free, so that its edges are
//! tested. Time runs by the order of the points; they come from a page or a log as plain words.

use crate::store::model::Chart;

/// Where the line goes, from 0 to 1, left to right and bottom to top.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub line: Vec<(f32, f32)>,
    /// How far right the mark is.
    pub mark: Option<f32>,
    /// What the top of the box stands for.
    pub top: f64,
}

/// A round number a little over `v`: 19 gives 20, 22 gives 25.
fn over(v: f64) -> f64 {
    if v <= 0. {
        return 1.;
    }
    let unit = 10f64.powf(v.log10().floor());
    let steps = [1., 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.];
    let step = steps.iter().find(|s| *s * unit >= v).unwrap_or(&10.);
    step * unit
}

/// `None` with too few numbers for a line.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // shares of a small box
pub fn drawn(c: &Chart) -> Option<Drawn> {
    let last = c.points.len().checked_sub(1).filter(|n| *n > 0)?;
    let fine = |v: f64| v.is_finite() && v >= 0.;
    if !c.points.iter().all(|p| fine(p.value)) {
        return None;
    }
    let top = over(c.points.iter().map(|p| p.value).fold(0., f64::max));
    let x = |i: usize| i as f32 / last as f32;
    let line = c.points.iter().enumerate();
    let line = line.map(|(i, p)| (x(i), (p.value / top) as f32)).collect();
    // Between the points around it, by how their times compare as words: 14:05 < 14:07 < 14:10.
    let mark = c.mark.as_ref().and_then(|m| {
        let after = c.points.iter().position(|p| p.at >= m.at)?;
        let on = c.points[after].at == m.at;
        match (after, on) {
            (0, false) => None,
            (_, true) => Some(x(after)),
            _ => Some(f32::midpoint(x(after - 1), x(after))),
        }
    });
    Some(Drawn { line, mark, top })
}

/// A number as written beside the box: 20, 0.5.
#[must_use]
pub fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{Mark, Point};

    fn chart(points: &[(&str, f64)], mark: &str) -> Chart {
        let points = points.iter().map(|(at, value)| Point {
            at: (*at).into(),
            value: *value,
        });
        Chart {
            points: points.collect(),
            mark: Some(Mark {
                at: mark.into(),
                text: "#482".into(),
            }),
            ..Chart::default()
        }
    }

    #[test]
    fn the_top_is_round_and_the_mark_between_its_neighbours() {
        let d = drawn(&chart(
            &[("14:00", 0.), ("14:05", 0.4), ("14:10", 19.)],
            "14:07",
        ))
        .unwrap();
        assert!((d.top - 20.).abs() < 1e-9);
        assert_eq!(d.mark, Some(0.75));
        assert_eq!(d.line[2], (1., 0.95));
        assert!((over(22.) - 25.).abs() < 1e-9 && (over(0.4) - 0.4).abs() < 1e-9);
        assert_eq!((number(20.), number(0.5)), ("20".into(), "0.5".into()));
    }

    #[test]
    fn what_makes_no_line_is_not_drawn() {
        assert_eq!(drawn(&chart(&[("14:00", 1.)], "14:00")), None);
        assert_eq!(drawn(&chart(&[("1", 1.), ("2", f64::NAN)], "1")), None);
        let early = drawn(&chart(&[("14:00", 0.), ("14:05", 0.)], "13:00")).unwrap();
        assert_eq!((early.mark, early.line[1].1), (None, 0.));
    }
}
