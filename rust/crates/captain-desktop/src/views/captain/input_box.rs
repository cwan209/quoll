//! The input box under the conversation: the message being quoted, the notes and images waiting to
//! go, the text with the list `@` opens, and the buttons that listen and add images.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, TestSupportExt as _, div};

use super::dictate::Dictation;
use super::noted;
use super::picker::{self, Picker};
use super::quote::QuoteBar;
use super::tray::Tray;
use crate::store::Store;
use crate::t;
use crate::ui::diagram::notes::Notes;
use crate::ui::glyph::Glyph;
use crate::ui::parts;

#[allow(clippy::too_many_arguments)] // the parts of one box
pub fn render(
    input: &Entity<TextareaState>,
    tray: &Entity<Tray>,
    quote: &Entity<QuoteBar>,
    notes: &Entity<Notes>,
    picker: &Entity<Picker>,
    dictation: &Entity<Dictation>,
    store: &Entity<Store>,
    cx: &App,
) -> impl IntoElement + use<> {
    let (paste, pick) = (tray.clone(), tray.clone());
    let text = Textarea::new(input)
        .token(picker::token(store))
        .on_paste(move |item, _, cx| paste.update(cx, |t, cx| t.paste(item, cx)));
    let speak = dictation.clone();
    div()
        .id("captain-input")
        .test_support()
        .aria_label(t!("跟 Quoll 说", "Talk to Quoll"))
        .p_2()
        .on_modifiers_changed(move |ev, window, cx| {
            speak.update(cx, |d, cx| d.modifiers(ev.modifiers, window, cx));
        })
        .child(quote.clone())
        .children(noted::render(notes, cx))
        .child(tray.clone())
        .child(dictation.clone())
        .child(
            h_flex()
                .gap_2()
                .items_end()
                .child(Picker::around(picker, text))
                .children(Dictation::button(dictation, cx))
                .child(
                    parts::icon("captain-image", Glyph::AddImage, t!("图片", "Image"), cx)
                        .tooltip(t!(
                            "加图片：也可以直接 ⌘V 粘贴截图，或把图片拖进来",
                            "Add images. You can also paste a screenshot with ⌘V or drop images here"
                        ))
                        .on_click(move |_, _, cx| pick.update(cx, |_, cx| Tray::pick(cx))),
                ),
        )
}
