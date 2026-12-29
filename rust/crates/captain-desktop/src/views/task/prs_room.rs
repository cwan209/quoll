//! The part of a PR's line that gives way: its title, and beside it what else is known. What has
//! no room is left out whole. Squeezed together, a long title left "D…" and "In re…" of them, which
//! say nothing and still have to be read (Luke 12/29).

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Size, Style, Window, point, px, relative, rems, size,
};

/// Between the title and each of the rest (rems).
const GAP: f32 = 0.75;
/// The title keeps this much of the room before anything stands beside it.
const TITLE: f32 = 0.6;

/// How many of `facts` (their widths, the most important first) stand beside a title that would
/// like to be `title` wide.
fn fitting(title: f32, facts: &[f32], gap: f32, room: f32) -> usize {
    let mut left = room - title.min(room * TITLE);
    facts
        .iter()
        .take_while(|w| {
            left -= *w + gap;
            left >= 0.
        })
        .count()
}

pub(super) struct Room {
    title: AnyElement,
    /// The most important first.
    facts: Vec<AnyElement>,
    /// The first fact is a sentence, which still says something cut short.
    sentence: bool,
}

impl Room {
    /// `title` has to cut itself short in a narrow place.
    pub fn new(title: impl IntoElement, facts: Vec<AnyElement>, sentence: bool) -> Self {
        Self {
            title: title.into_any_element(),
            facts,
            sentence,
        }
    }
}

impl Element for Room {
    /// The sizes the title and the facts would like.
    type RequestLayoutState = (Size<Pixels>, Vec<Size<Pixels>>);
    /// How many facts are up.
    type PrepaintState = usize;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let any = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let title = self.title.layout_as_root(any, window, cx);
        let facts: Vec<_> = self
            .facts
            .iter_mut()
            .map(|f| f.layout_as_root(any, window, cx))
            .collect();
        let high = facts.iter().fold(title.height, |h, f| h.max(f.height));
        let style = Style {
            size: size(relative(1.).into(), high.into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), (title, facts))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (title, facts): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> usize {
        let gap = rems(GAP).to_pixels(window.rem_size());
        let room = bounds.size.width;
        if let (true, Some(first)) = (self.sentence, facts.first_mut()) {
            let left = room - title.width.min(room * TITLE) - gap;
            first.width = first.width.min(left.max(px(0.)));
        }
        let widths: Vec<f32> = facts.iter().map(|f| f32::from(f.width)).collect();
        let up = fitting(
            f32::from(title.width),
            &widths,
            f32::from(gap),
            f32::from(room),
        );
        let beside = facts[..up].iter().fold(px(0.), |w, f| w + f.width + gap);
        let width = title.width.min(room - beside).max(px(0.));
        let mid = |high: Pixels| (bounds.size.height - high) / 2.;
        let space = size(
            AvailableSpace::Definite(width),
            AvailableSpace::Definite(title.height),
        );
        self.title.layout_as_root(space, window, cx);
        let at = bounds.origin + point(px(0.), mid(title.height));
        self.title.prepaint_at(at, window, cx);
        let mut x = width;
        for (fact, wide) in self.facts.iter_mut().zip(facts.iter()).take(up) {
            x += gap;
            fact.layout_as_root(wide.map(AvailableSpace::Definite), window, cx);
            fact.prepaint_at(bounds.origin + point(x, mid(wide.height)), window, cx);
            x += wide.width;
        }
        up
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        up: &mut usize,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.title.paint(window, cx);
        for fact in self.facts.iter_mut().take(*up) {
            fact.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn the_least_important_go_first_and_whole() {
        let facts = [40., 60., 200.];
        assert_eq!(fitting(300., &facts, 10., 1000.), 3);
        // A long title keeps its share, and the rest has what is left.
        assert_eq!(fitting(900., &facts, 10., 1000.), 3);
        assert_eq!(fitting(900., &facts, 10., 500.), 2);
        assert_eq!(fitting(900., &facts, 10., 200.), 1);
        assert_eq!(fitting(900., &facts, 10., 100.), 0);
        // A short one leaves them more.
        assert_eq!(fitting(100., &facts, 10., 440.), 3);
        // Nothing smaller takes the place of what had no room.
        assert_eq!(fitting(300., &[300., 10.], 10., 500.), 0);
        assert_eq!(fitting(300., &[], 10., 0.), 0);
    }
}
