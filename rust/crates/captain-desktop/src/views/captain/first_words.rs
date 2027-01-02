//! Two first messages to pick from while nobody has talked to Quoll yet. A colleague met an empty
//! chat and had to think of something to ask (Luke 1/2). They name the repository worked in last,
//! so that a pick is a real request and not an example to fill in.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use captain_client::CallOptions;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Context, SharedString, TestSupportExt as _, Window, div, rems};
use serde_json::{Value, json};

use super::mode;
use crate::app::nav;
use crate::store::model::Data;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::{t, tf};

/// Nobody ever talked to Quoll here.
#[must_use]
pub fn never_talked(d: &Data) -> bool {
    d.connected
        && d.captain
            .as_ref()
            .is_some_and(|c| c.run.is_none() && matches!(c.mode.as_str(), "" | "off"))
}

/// Every repository of `system.repos`' answer, as its name and folder.
fn repos(v: &Value) -> Vec<(String, PathBuf)> {
    let Some(ws) = v["workspace"].as_str().map(Path::new) else {
        return Vec::new();
    };
    if v["workspaceIsRepo"] == true {
        let name = ws.file_name().map(|n| n.to_string_lossy().into_owned());
        return name.map(|n| (n, ws.to_path_buf())).into_iter().collect();
    }
    let names = v["repos"].as_array().into_iter().flatten();
    names
        .filter_map(Value::as_str)
        .map(|n| (n.to_owned(), ws.join(n)))
        .collect()
}

/// The one worked in last: git writes its index with every `add`, commit and switch.
fn latest(all: Vec<(String, PathBuf)>) -> Option<String> {
    let used = |dir: &Path| {
        std::fs::metadata(dir.join(".git/index"))
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    // The first of those that say nothing.
    all.into_iter()
        .rev()
        .max_by_key(|(_, dir)| used(dir))
        .map(|(name, _)| name)
}

#[derive(Debug, Default)]
pub struct FirstWords {
    asked: bool,
    repo: Option<String>,
}

impl FirstWords {
    #[must_use]
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = nav::store(cx);
        cx.observe(&store, |this, _, cx| this.look(cx)).detach();
        let mut this = Self::default();
        this.look(cx);
        this
    }

    #[must_use]
    pub const fn has_any(&self) -> bool {
        self.repo.is_some()
    }

    /// Again after each connection: the folder may be another one then.
    fn look(&mut self, cx: &mut Context<Self>) {
        let store = nav::store(cx).read(cx);
        if !never_talked(store.data()) {
            self.asked = false;
            return;
        }
        if std::mem::replace(&mut self.asked, true) {
            return;
        }
        let reply = store.call("system.repos", &json!({}), &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            let Ok(v) = reply.await else { return };
            let repo = cx.background_spawn(async move { latest(repos(&v)) }).await;
            let _ = this.update(cx, |this, cx| {
                this.repo = repo;
                cx.notify();
            });
        })
        .detach();
    }
}

fn pick(
    id: &'static str,
    say: String,
    note: &'static str,
    cx: &Context<FirstWords>,
) -> impl IntoElement {
    let border = Tone::Border.hsla(cx);
    let words = say.clone();
    parts::row(id, false, cx)
        .test_support()
        .aria_label(SharedString::from(say.clone()))
        .px_3()
        .py_2()
        .border_1()
        .border_color(border)
        .child(
            v_flex()
                .child(say)
                .child(div().text_sm().text_color(Tone::Muted.hsla(cx)).child(note)),
        )
        .on_click(move |ev, _, cx| {
            if ev.click_count() == 1 {
                mode::say(words.clone(), cx);
            }
        })
}

impl Render for FirstWords {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let out = v_flex().max_w(rems(34.)).gap_2();
        let Some(repo) = self.repo.clone() else {
            return out;
        };
        out.child(div().child(t!(
            "想先做什么？点一个，或者直接写。",
            "What first? Pick one, or write your own."
        )))
        .child(pick(
            "first-words-explain",
            tf!(
                "讲讲 {repo} 这个仓库是怎么搭的",
                "Explain how the {repo} repository is built"
            ),
            t!("只看，不改东西", "Only reads, changes nothing"),
            cx,
        ))
        .child(pick(
            "first-words-fix",
            tf!(
                "在 {repo} 里找一个小问题，修好",
                "Find one small problem in {repo} and fix it"
            ),
            t!(
                "先给你看计划，你点头再动手",
                "Shows you a plan first, and waits for your yes"
            ),
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_used_last_is_named() {
        let d = tempfile::tempdir().unwrap();
        for r in ["api", "shop", "web"] {
            std::fs::create_dir_all(d.path().join(r).join(".git")).unwrap();
        }
        let said = json!({"workspace": d.path(), "workspaceIsRepo": false, "repos": ["api", "shop", "web"]});
        assert_eq!(latest(repos(&said)).as_deref(), Some("api"));
        std::fs::write(d.path().join("shop/.git/index"), "").unwrap();
        assert_eq!(latest(repos(&said)).as_deref(), Some("shop"));
        let one = json!({"workspace": "/u/blog", "workspaceIsRepo": true, "repos": []});
        assert_eq!(latest(repos(&one)).as_deref(), Some("blog"));
        let none = json!({"workspace": "/", "workspaceIsRepo": false, "repos": []});
        assert_eq!(latest(repos(&none)), None);
        assert_eq!(latest(repos(&json!({}))), None);
    }
}
