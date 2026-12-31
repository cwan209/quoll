//! What in a diagram a note can be about: its boxes, its lines and its groups, each with the words
//! that say which one it is, to the person and to Quoll.

use super::erd::Erd;
use super::layout::{Placed, Rect};
use super::parse::Graph;
use super::sequence::{Item, Sequence};
use super::sequence_layout::{self, Words};
use crate::tf;

type Pair = (f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// No other spot of the diagram has the same.
    pub what: String,
    pub area: Area,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Area {
    Box(Rect),
    /// Its bends, and where its words are.
    Line(Vec<Pair>, Option<Rect>),
    /// Around other spots, so what lies in it goes first.
    Frame(Rect),
}

impl Area {
    /// Where its note's number stands, and what the box to write in leaves free.
    #[must_use]
    pub fn rect(&self) -> Rect {
        match self {
            Self::Box(r) | Self::Frame(r) | Self::Line(_, Some(r)) => *r,
            Self::Line(points, None) => {
                let (x, y) = middle(points);
                Rect { x, y, w: 0., h: 0. }
            }
        }
    }
}

/// The spot at a point of the picture; a line is hit from `near` away.
#[must_use]
pub fn hit(spots: &[Spot], at: Pair, near: f32) -> Option<usize> {
    let size = |r: &Rect| r.w * r.h;
    let smallest = |frames: bool| {
        let of = |s: &Spot| match &s.area {
            Area::Box(r) if !frames => holds(r, at).then(|| size(r)),
            Area::Frame(r) if frames => holds(r, at).then(|| size(r)),
            _ => None,
        };
        let held = spots.iter().enumerate();
        held.filter_map(|(i, s)| Some((i, of(s)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    };
    let line = || {
        let of = |s: &Spot| match &s.area {
            Area::Line(_, Some(r)) if holds(r, at) => Some(0.),
            Area::Line(points, _) => Some(away(points, at)).filter(|d| *d <= near),
            _ => None,
        };
        let held = spots.iter().enumerate();
        held.filter_map(|(i, s)| Some((i, of(s)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    };
    let found = smallest(false).or_else(line).or_else(|| smallest(true));
    found.map(|(i, _)| i)
}

fn holds(r: &Rect, (x, y): Pair) -> bool {
    (r.x..=r.right()).contains(&x) && (r.y..=r.bottom()).contains(&y)
}

/// From the line to the point.
fn away(points: &[Pair], (x, y): Pair) -> f32 {
    let one = |a: Pair, b: Pair| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let along = ((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(0.001);
        let along = along.clamp(0., 1.);
        (x - a.0 - along * dx).hypot(y - a.1 - along * dy)
    };
    points
        .windows(2)
        .map(|w| one(w[0], w[1]))
        .fold(f32::MAX, f32::min)
}

/// Half way along the line.
fn middle(points: &[Pair]) -> Pair {
    let long = |w: &[Pair]| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
    let mut left = points.windows(2).map(long).sum::<f32>() / 2.;
    for w in points.windows(2) {
        let l = long(w);
        if left <= l && l > 0. {
            let k = left / l;
            return (
                w[0].0 + (w[1].0 - w[0].0) * k,
                w[0].1 + (w[1].1 - w[0].1) * k,
            );
        }
        left -= l;
    }
    points.first().copied().unwrap_or_default()
}

/// The words of a label on one line, without what the note's own marks are made of.
fn words(lines: &[String]) -> String {
    let all = lines.join(" ").replace('*', "");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn between(from: &str, to: &str, said: &str) -> String {
    if said.is_empty() {
        format!("{from} → {to}")
    } else {
        tf!("{} → {}（{}）", "{} → {} ({})", from, to, said)
    }
}

/// Two boxes with the same words are told apart by their order in the diagram's text.
fn told_apart(mut spots: Vec<Spot>) -> Vec<Spot> {
    for i in (0..spots.len()).rev() {
        let what = &spots[i].what;
        let before = spots[..i].iter().filter(|s| s.what == *what).count();
        if before > 0 {
            spots[i].what = tf!("{}，第 {} 个", "{}, no. {}", what, before + 1);
        }
    }
    spots
}

#[must_use]
pub fn flow(graph: &Graph, placed: &Placed) -> Vec<Spot> {
    let name = |i: usize| (graph.nodes.get(i)).map_or_else(String::new, |n| words(&n.label));
    let boxes = (0..graph.nodes.len())
        .zip(&placed.nodes)
        .map(|(i, r)| (name(i), Area::Box(*r)));
    let lines = (graph.edges.iter().zip(&placed.routes).zip(&placed.labels)).map(|((e, l), at)| {
        let said = e.label.iter().cloned().collect::<Vec<_>>();
        let what = between(&name(e.from), &name(e.to), &words(&said));
        (what, Area::Line(l.clone(), *at))
    });
    let groups = (graph.groups.iter().zip(&placed.groups))
        .map(|(g, r)| (words(std::slice::from_ref(&g.title)), Area::Frame(*r)));
    collected(boxes.chain(lines).chain(groups))
}

fn collected(all: impl Iterator<Item = (String, Area)>) -> Vec<Spot> {
    let named = all.filter(|(what, _)| !what.is_empty());
    told_apart(named.map(|(what, area)| Spot { what, area }).collect())
}

#[must_use]
pub fn sequence(seq: &Sequence, placed: &sequence_layout::Placed) -> Vec<Spot> {
    let name = |i: usize| seq.people.get(i).map_or_else(String::new, |n| words(n));
    let mut all: Vec<(String, Area)> = (0..seq.people.len())
        .zip(&placed.people)
        .map(|(i, r)| (name(i), Area::Box(*r)))
        .collect();
    // The layout puts these down in the order of the steps.
    let (mut said, mut notes) = (placed.words.iter(), placed.notes.iter());
    let mut arrows = placed.arrows.iter();
    for item in &seq.items {
        let boxed = |w: &Words| (words(&w.lines), Area::Box(w.at));
        match item {
            Item::Message { from, to, text, .. } => {
                if let (Some(w), Some(a)) = (said.next(), arrows.next()) {
                    let what = between(&name(*from), &name(*to), &words(text));
                    all.push((what, Area::Line(a.points.clone(), Some(w.at))));
                }
            }
            Item::Note { .. } => all.extend(notes.next().map(boxed)),
            Item::Open(_) | Item::Split(_) => all.extend(said.next().map(boxed)),
            Item::Close => {}
        }
    }
    collected(all.into_iter())
}

/// `rows` has the places of each table's fields.
#[must_use]
pub fn erd(erd: &Erd, placed: &Placed, rows: &[Vec<Rect>]) -> Vec<Spot> {
    let name = |i: usize| erd.tables.get(i).map_or("", |t| t.name.as_str());
    let tables = (erd.tables.iter().zip(&placed.nodes))
        .map(|(t, r)| (words(std::slice::from_ref(&t.name)), Area::Box(*r)));
    let fields = erd.tables.iter().zip(rows).flat_map(|(t, rows)| {
        let of = move |name: &str| words(&[format!("{}.{name}", t.name)]);
        (t.fields.iter().zip(rows)).map(move |(f, r)| (of(&f.name), Area::Box(*r)))
    });
    let lines =
        (erd.relations.iter().zip(&placed.routes).zip(&placed.labels)).map(|((r, route), at)| {
            let said = r.label.iter().cloned().collect::<Vec<_>>();
            let what = between(name(r.from), name(r.to), &words(&said));
            (what, Area::Line(route.clone(), *at))
        });
    collected(tables.chain(fields).chain(lines))
}

#[cfg(test)]
mod tests {
    use super::super::compound::layout;
    use super::super::{parse, sequence as seq};
    use super::*;

    fn flow_of(src: &str) -> Vec<Spot> {
        let graph = parse::parse(src).unwrap();
        let sizes = vec![(80., 30.); graph.nodes.len()];
        let labels: Vec<_> = graph
            .edges
            .iter()
            .map(|e| e.label.as_ref().map(|_| (40., 16.)))
            .collect();
        flow(&graph, &layout(&graph, &sizes, &labels))
    }

    fn at(spots: &[Spot], what: &str) -> Pair {
        let r = spots.iter().find(|s| s.what == what).unwrap().area.rect();
        (r.x + r.w / 2., r.y + r.h / 2.)
    }

    #[test]
    fn a_click_finds_the_box_the_line_or_the_group_it_is_on() {
        let spots = flow_of(
            "graph TD\n subgraph G[后台]\n A[登记] -->|两周后| B[提醒]\n end\n B --> C[登记]",
        );
        let whats: Vec<&str> = spots.iter().map(|s| s.what.as_str()).collect();
        assert_eq!(
            whats,
            [
                "登记",
                "提醒",
                "登记，第 2 个",
                "登记 → 提醒（两周后）",
                "提醒 → 登记",
                "后台"
            ]
        );
        for (i, what) in whats.iter().enumerate().take(5) {
            assert_eq!(hit(&spots, at(&spots, what), 6.), Some(i), "{what}");
        }
        // In the group, beside its boxes.
        let frame = spots[5].area.rect();
        assert_eq!(hit(&spots, (frame.x + 1., frame.y + 1.), 6.), Some(5));
        assert_eq!(hit(&spots, (-50., -50.), 6.), None);
    }

    #[test]
    fn a_line_without_words_is_hit_from_a_little_away() {
        let spots = flow_of("graph TD\n A[a] --> B[b]");
        let (x, y) = at(&spots, "a → b");
        assert_eq!(hit(&spots, (x + 5., y), 6.), Some(2));
        assert_eq!(hit(&spots, (x + 7., y), 6.), None);
    }

    #[test]
    fn a_step_of_a_sequence_says_who_and_what() {
        let src = "sequenceDiagram\n participant A as 读者\n participant B as 登记页\n A->>B: 借书\n Note over B: 先查\n loop 每天\n B-->>A: 提醒\n end";
        let s = seq::parse(src).unwrap();
        let measure = |l: &str| l.chars().map(|_| 12.).sum::<f32>();
        let spots = sequence(&s, &sequence_layout::layout(&s, &measure));
        let whats: Vec<&str> = spots.iter().map(|s| s.what.as_str()).collect();
        assert_eq!(
            whats,
            [
                "读者",
                "登记页",
                "读者 → 登记页（借书）",
                "先查",
                "loop 每天",
                "登记页 → 读者（提醒）"
            ]
        );
        for (i, what) in whats.iter().enumerate() {
            assert_eq!(hit(&spots, at(&spots, what), 6.), Some(i), "{what}");
        }
    }
}
