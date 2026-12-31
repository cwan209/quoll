//! A place in a picture that is a file: a point, or a part framed with ⇧ held. A picture has no
//! names to tell a note by, so the note says where it is, in percent of the picture, and is found
//! again from those words.

use super::layout::Rect;
use super::spots::{Area, Spot};
use super::zoom::Pair;
use crate::{t, tf};

const STARTS: [&str; 2] = ["图片「", "picture “"]; // lang: as-is
const POINTS: [&str; 2] = ["点 ", "point "]; // lang: as-is
const PARTS: [(&str, &str); 2] = [("框 ", " 到 "), ("frame ", " to ")]; // lang: as-is

/// The file a note is on, as Quoll is told of it.
#[must_use]
pub fn about(name: &str, path: &str) -> String {
    tf!("图片「{}」{}", "picture “{}” {}", name, path)
}

/// The path in [`about`].
#[must_use]
pub fn path_of(about: &str) -> Option<&str> {
    let rest = STARTS.iter().find_map(|start| about.strip_prefix(start))?;
    let at = rest.find("」/").or(rest.find("” /"))?; // lang: as-is
    let path = &rest[at..];
    path.find('/').map(|i| &path[i..])
}

/// A point has no size.
#[must_use]
pub fn point_at(at: Pair, size: Pair) -> String {
    tf!("点 {}", "point {}", percent(at, size))
}

/// The part between two corners, whichever they are.
#[must_use]
pub fn frame(a: Pair, b: Pair, size: Pair) -> String {
    let first = percent((a.0.min(b.0), a.1.min(b.1)), size);
    let last = percent((a.0.max(b.0), a.1.max(b.1)), size);
    tf!("框 {} 到 {}", "frame {} to {}", first, last)
}

fn percent(at: Pair, size: Pair) -> String {
    let of = |at: f32, all: f32| (at / all.max(1.) * 100.).clamp(0., 100.);
    format!("({:.1}%, {:.1}%)", of(at.0, size.0), of(at.1, size.1))
}

/// The place those words name, in a picture of this size. None: they name a box or a line.
#[must_use]
pub fn area(what: &str, size: Pair) -> Option<Area> {
    let pair = |s: &str| {
        let (x, y) = s.strip_prefix('(')?.strip_suffix("%)")?.split_once("%, ")?;
        let of = |s: &str, all: f32| Some(s.parse::<f32>().ok()?.clamp(0., 100.) / 100. * all);
        Some((of(x, size.0)?, of(y, size.1)?))
    };
    if let Some(at) = POINTS.iter().find_map(|start| what.strip_prefix(start)) {
        let (x, y) = pair(at)?;
        return Some(Area::Box(Rect { x, y, w: 0., h: 0. }));
    }
    let ends = |(start, to): &(&str, &str)| what.strip_prefix(start)?.split_once(to);
    let (a, b) = PARTS.iter().find_map(ends)?;
    let (a, b) = (pair(a)?, pair(b)?);
    Some(Area::Frame(Rect {
        x: a.0,
        y: a.1,
        w: b.0 - a.0,
        h: b.1 - a.1,
    }))
}

#[must_use]
pub fn spot(what: &str, size: Pair) -> Option<Spot> {
    Some(Spot {
        what: what.to_owned(),
        area: area(what, size)?,
    })
}

/// What a note is about, short, for the person: they see its number on the picture.
#[must_use]
pub fn shown(what: &str) -> &str {
    match area(what, (1., 1.)) {
        Some(Area::Frame(_)) => t!("图上一片", "Part of the picture"),
        Some(_) => t!("图上一处", "Spot on the picture"),
        None => what,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_found_again_from_its_words() {
        let size = (200., 100.);
        let at = point_at((50., 25.), size);
        assert_eq!(at, "点 (25.0%, 25.0%)");
        assert_eq!(area(&at, size).unwrap().rect().x, 50.);
        let part = frame((150., 80.), (50., 20.), size);
        assert_eq!(part, "框 (25.0%, 20.0%) 到 (75.0%, 80.0%)");
        let Some(Area::Frame(r)) = area(&part, size) else {
            panic!("no frame");
        };
        assert_eq!((r.x, r.y, r.w, r.h), (50., 20., 100., 60.));
        assert_eq!(point_at((-9., 900.), size), "点 (0.0%, 100.0%)");
        assert!(area("frame (1%, 2%) to (3%, 4%)", size).is_some());
    }

    #[test]
    fn a_box_that_reads_like_a_place_is_none() {
        for what in ["还书", "点 菜", "框 架", "point of sale", "点 (a%, 2%)"] {
            assert!(area(what, (9., 9.)).is_none(), "{what}");
            assert_eq!(shown(what), what);
        }
        assert_eq!(shown("点 (1.0%, 2.0%)"), "图上一处");
    }

    #[test]
    fn a_picture_is_told_by_its_path() {
        let path = "/a b/「x」/ui.png";
        assert_eq!(path_of(&about("ui.png", path)), Some(path));
        assert_eq!(path_of("流程图「借书」"), None);
        assert_eq!(path_of("流程图「a」/b」"), None);
    }
}
