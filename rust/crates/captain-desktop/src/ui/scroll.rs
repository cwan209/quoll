//! The scroll bar of a long page. It always shows while there is more than fits: gpui-kit's own
//! follows the Mac's setting and hides until the page moves, so a long plan looked as if it ended
//! at the window's edge (Luke 12/24).

use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::prelude::*;
use gpui_kit::{Div, ScrollHandle, div};

/// `area`, which scrolls with `handle`, with a bar at its right edge. The result fills its parent.
pub fn with_bar<H: ScrollbarHandle + Clone>(area: impl IntoElement, handle: &H) -> Div {
    div()
        .relative()
        .size_full()
        .min_h_0()
        .child(area)
        .child(Scrollbar::vertical(handle).mode(ScrollbarMode::Always))
}

/// A whole page that scrolls, with its bar. The page's view holds `handle`: what an element keeps for
/// itself is gone as soon as another page is on screen, and coming back began at the top again.
pub fn page(
    handle: &ScrollHandle,
    area: impl StatefulInteractiveElement + Styled + IntoElement,
) -> Div {
    let area = area.size_full().overflow_y_scroll();
    with_bar(area.track_scroll(handle), handle)
}
