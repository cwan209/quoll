//! A picture in a message. One that stands between words was as wide as the bubble and as tall as it
//! came: a long page's pushed the "done" above it out of the window (Mac mini 12/31).

use std::path::{Path, PathBuf};

use gpui_kit::base::MarkdownExtensions;
use gpui_kit::base::text::{MarkdownNode, markdown_ast::Node};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, EntityId, ImageSource, ObjectFit, SharedString, TestSupportExt as _, div, img, px,
};

use super::attach::{self, Saved};
use super::rich;
use crate::ui::diagram::page::PictureFile;
use crate::ui::pictures;
use crate::views::home::beside as panel;
use crate::{t, tf};

/// The custom block's name in gpui-kit's Markdown tree.
const NAME: &str = "captain-picture";

/// `ext` with a picture on this Mac that is a paragraph of its own (`rich::sanitize` makes it one)
/// drawn as those at the end of a message. `text`: the view it stands in.
#[must_use]
pub fn extend(ext: MarkdownExtensions, text: EntityId) -> MarkdownExtensions {
    ext.block_parser(|node, _| {
        let image = alone(node)?;
        // One that cannot be measured (an SVG, a file not there yet) stays Markdown's.
        attach::shown_size(&image.path)?;
        let name = image.name.clone();
        Some(MarkdownNode::new(NAME, image).text(name))
    })
    .block_renderer(NAME, move |node, _, cx| match node.data::<Saved>() {
        Some(image) => {
            let at = node.source_range().map_or(0, |r| r.start);
            let file = pictures::file(text, &image.path, cx);
            picture(&format!("captain-pic-at-{at}"), image.clone(), file)
        }
        None => div().into_any_element(),
    })
}

fn alone(node: &Node) -> Option<Saved> {
    let Node::Paragraph(p) = node else {
        return None;
    };
    let [Node::Link(link)] = p.children.as_slice() else {
        return None;
    };
    let [Node::Image(image)] = link.children.as_slice() else {
        return None;
    };
    let path: PathBuf = rich::local(&image.url).filter(|_| link.url == image.url)?;
    Some(Saved {
        name: if image.alt.is_empty() {
            file_name(&path)
        } else {
            image.alt.clone()
        },
        path,
    })
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// An image of a message, small enough to read on past it. A click opens it
/// beside the chat.
pub fn picture(id: &str, image: Saved, file: ImageSource) -> AnyElement {
    let shown = match attach::shown_size(&image.path) {
        Some((w, h)) => img(file)
            .w(px(w))
            .h(px(h))
            .max_w_full()
            .object_fit(ObjectFit::Contain)
            .rounded_md()
            .into_any_element(),
        // The file is gone.
        None => div().child(format!("🖼 {}", image.name)).into_any_element(),
    };
    div()
        .id(SharedString::from(id.to_owned()))
        .test_support()
        .aria_label(SharedString::from(tf!("图片 {}", "Image {}", image.name)))
        .max_w_full()
        .flex()
        .items_start()
        .py_1()
        .child(
            div()
                .id("open")
                .max_w_full()
                .cursor_pointer()
                .tooltip(|window, cx| {
                    Tooltip::new(t!("点开看原图", "Open full size")).build(window, cx)
                })
                .on_click(move |_, _, cx| {
                    if !panel::show_picture(PictureFile::read(&image.path), cx) {
                        cx.open_with_system(&image.path);
                    }
                })
                .child(shown),
        )
        .into_any_element()
}
