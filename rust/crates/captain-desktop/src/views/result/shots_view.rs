//! The pictures of [`super::shots`] on the 产出 page, large: what was made, before any word.

use std::path::PathBuf;
use std::time::SystemTime;

use captain_client::{CallOptions, Env};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncApp, ElementId, Entity, Global, ObjectFit, SharedString,
    TestSupportExt as _, div, img, px,
};

use super::shots::{self, Shot, Shots, Took};
use crate::store::Store;
use crate::store::model::ago;
use crate::ui::open_path;
use crate::ui::paths::{PathRef, Target};
use crate::ui::tone::Tone;
use crate::views::task::menu::calls::Call;
use crate::views::task::shipped;
use crate::{t, tf};

/// Both stand side by side in the page's width.
const HEIGHT: f32 = 340.;
const GAP: f32 = 12.;
/// The page's width without its edges.
const ROOM: f32 = 712.;

/// Another home than the app's own, in tests.
#[derive(Debug)]
pub struct Home(pub PathBuf);

impl Global for Home {}

pub async fn read(store: &Entity<Store>, task: &str, cx: &mut AsyncApp) -> Shots {
    let (home, tasks) = cx.update(|cx| {
        let home = cx.try_global::<Home>().map(|h| h.0.clone());
        let home = home.unwrap_or_else(|| Env::from_process().captain_home());
        (home, shots::tasks(store.read(cx).data(), task))
    });
    let ask = |c: Call, cx: &mut AsyncApp| {
        cx.update(|cx| {
            let store = store.read(cx);
            store.call(c.method, &c.params, &CallOptions::default(), cx)
        })
    };
    let mut all = Vec::new();
    for task in tasks {
        let list = ask(shots::runs_call(&task), cx).await;
        let took = Took {
            runs: list.map(|l| shots::runs(&l)).unwrap_or_default(),
            task,
            since: None,
        };
        // Most tasks have none, and a history can be long.
        if took.any(&home) {
            all.push(took);
        }
    }
    for took in &mut all {
        let (mut items, mut cursor) = (Vec::new(), None::<String>);
        for _ in 0..shipped::MAX_PAGES {
            let page = ask(shipped::history_call(&took.task, cursor.as_deref()), cx).await;
            let (more, next) = page.map(|v| shipped::read_page(&v)).unwrap_or_default();
            items.extend(more);
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        took.since = shots::asked_anew(&items);
    }
    cx.background_spawn(async move { shots::read(&home, &all) })
        .await
}

pub fn show(s: &Shots, cx: &App) -> Option<AnyElement> {
    let last = [&s.desktop, &s.phone].into_iter().flatten().chain(&s.kept);
    let at = last.map(|s| s.at).max()?;
    let since = SystemTime::now().duration_since(at).unwrap_or_default();
    let when = ago(i64::try_from(since.as_secs()).unwrap_or(i64::MAX));
    let pictures = h_flex()
        .items_start()
        .gap(px(GAP))
        .children(kept(&s.kept, cx))
        .children(s.desktop.as_ref().map(|s| {
            let name = t!("电脑上的样子", "On a computer");
            picture("result-shot-desktop".into(), name, s, cx).flex_1()
        }))
        .children(s.phone.as_ref().map(|s| {
            let name = t!("手机上的样子", "On a phone");
            picture("result-shot-phone".into(), name, s, cx)
                .flex_none()
                .w(px(HEIGHT * s.shape()))
        }));
    // It is a picture, and the page may have changed since.
    let note = tf!("agent 截的图，{when}", "Pictures by the agent, {when}");
    let shown = v_flex()
        .gap_1()
        .child(pictures)
        .child(div().text_xs().text_color(Tone::Muted.hsla(cx)).child(note));
    Some(shown.into_any_element())
}

/// Those kept, whole: what lies beyond the edge may be what they were kept for.
fn kept(all: &[Shot], cx: &App) -> Vec<AnyElement> {
    #[allow(clippy::cast_precision_loss)] // a handful
    let gaps = GAP * all.len().saturating_sub(1) as f32;
    let shapes: f32 = all.iter().map(Shot::shape).sum();
    let height = HEIGHT.min((ROOM - gaps) / shapes.max(f32::EPSILON));
    let name = t!("agent 留作证明的图", "Kept by the agent as proof");
    let one = |(i, s): (usize, &Shot)| {
        let id = SharedString::from(format!("result-shot-{i}"));
        picture(id.into(), name, s, cx)
            .w(px(height * s.shape()))
            .h(px(height))
            .into_any_element()
    };
    all.iter().enumerate().map(one).collect()
}

fn picture(
    id: ElementId,
    name: &'static str,
    s: &Shot,
    cx: &App,
) -> impl Styled + IntoElement + use<> {
    let path = s.file.to_string_lossy().into_owned();
    div()
        .id(id)
        .test_support()
        .aria_label(SharedString::from(name))
        .min_w_0()
        .h(px(HEIGHT))
        .rounded_md()
        .border_1()
        .border_color(Tone::Border.hsla(cx))
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let path = path.clone();
            let target = Target::File(vec![PathRef { path, line: None }]);
            open_path::look(target, Vec::new(), cx).detach();
        })
        .child(img(s.file.clone()).size_full().object_fit(ObjectFit::Cover))
}
