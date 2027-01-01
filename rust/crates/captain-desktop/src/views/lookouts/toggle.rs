//! The switch itself, the same everywhere.

use gpui_kit::component::switch::Switch;
use gpui_kit::{App, SharedString};

use super::act;
use crate::store::model::Watched;
use crate::tf;
use crate::ui::tone::Tone;

/// The switch of a lookout, on its row, its page and in the chat.
#[must_use]
pub fn toggle(at: &str, w: &Watched, cx: &App) -> Switch {
    let (id, name) = (w.lookout.id.clone(), &w.lookout.name);
    Switch::new(SharedString::from(format!("{at}-{id}")))
        .checked(w.lookout.on)
        .color(Tone::Success.hsla(cx))
        .accessibility_label(tf!("看着「{name}」", "Keep an eye on “{name}”"))
        .on_change(move |on, _, cx| act::turn(&id, *on, cx))
}
