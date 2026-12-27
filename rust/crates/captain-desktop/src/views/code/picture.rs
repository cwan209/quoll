//! A picture of the task in the code tab, instead of the sentence that a binary file's content is
//! not shown. Its bytes are never sent: it is read from the folder the task works in.

use std::path::Path;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity};
use serde_json::json;

use super::model::parse;
use crate::app::nav;
use crate::views::artifacts::preview::readable_picture;
use crate::views::reader::doc::Doc;
use crate::views::reader::file::{Stamp, stamp};
use crate::views::task::editor::Dir;
use crate::views::task::files::is_picture;
use captain_client::CallOptions;

pub struct Picture {
    path: String,
    /// What the file was like when it was read.
    was: Option<Stamp>,
    doc: Entity<Doc>,
}

impl Picture {
    pub fn is(&self, path: &str) -> bool {
        self.path == path
    }

    pub fn draw(&self) -> AnyElement {
        self.doc.clone().into_any_element()
    }
}

/// Reads the picture at `path` and hands it to `done`: none when there is nothing to draw. `shown`
/// is the one on screen; while its file is the same, `done` is not called.
pub fn find<V: 'static>(
    task: &str,
    path: &str,
    shown: Option<&Picture>,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Option<Picture>, &mut Context<V>) + 'static,
) {
    if !is_picture(path) {
        return;
    }
    let before = shown.filter(|p| p.is(path)).map(|p| p.was);
    let params = json!({"taskId": task});
    let dir = nav::store(cx).update(cx, |s, cx| {
        s.call("code.dir", &params, &CallOptions::default(), cx)
    });
    let path = path.to_owned();
    cx.spawn(async move |this, cx| {
        let dir = dir.await.and_then(|v| parse::<Dir>("code.dir", v)).ok();
        // The person's own checkout may hold another version under the same name.
        let dir = dir.filter(|d| ["worktree", "plain"].contains(&d.kind.as_str()));
        let file = dir.map(|d| Path::new(&d.path).join(&path));
        let read = cx.background_spawn(async move {
            let file = file?;
            let was = stamp(&file);
            Some((was, readable_picture(&file)?))
        });
        let read = read.await;
        this.update(cx, |this, cx| {
            if let (Some(before), Some((was, _))) = (before, &read)
                && before == *was
            {
                return;
            }
            let picture = read.map(|(was, source)| Picture {
                path,
                was,
                doc: cx.new(|cx| Doc::new(source, None, cx)),
            });
            done(this, picture, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}
