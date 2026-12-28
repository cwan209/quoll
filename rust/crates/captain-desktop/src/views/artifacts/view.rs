//! The library's 成品 shelf (route `Artifacts`): what every task made, newest first, and the open
//! one on the right with its text when it is a file. Its button opens it where it lives: a PR or a
//! hosted report in the browser, a file in the person's editor.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Entity, ScrollHandle, SharedString, Subscription, Task,
    TestSupportExt as _, Window,
};
use serde_json::json;

use super::find;
use super::model::{Artifact, Open, matches, open_of, outputs, parse_list};
use super::preview::Preview;
use crate::app::nav;
use crate::app::routes::Route;
use crate::store::model::Data;
use crate::ui::open_path;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::archive::page::parse;
use crate::views::library::article::Text;
use crate::views::library::keys::{Rows, keys};
use crate::views::library::view::{self as library, Line, Scrolls};
use crate::views::library::{self as shelves, Shelf};
use crate::views::reader::file::stamp;
use crate::views::reader::text::prepare;
use crate::views::task::repo;
use crate::{t, tf};
use captain_client::CallOptions;

/// Builds the page for the `Artifacts` route.
pub fn page(_route: &Route, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| ArtifactsView::new(window, cx)).into()
}

/// What the article shows under the title.
enum Body {
    Reading,
    Text(Text),
    Note(&'static str),
}

#[allow(missing_debug_implementations)] // holds entities
pub struct ArtifactsView {
    search: Entity<InputState>,
    scroll: ScrollHandle,
    /// How far the article is scrolled.
    article_scroll: ScrollHandle,
    items: Vec<Artifact>,
    /// Of the tasks the store leaves out: what one made stays here when it is archived.
    archived: Titles,
    /// The tasks whose titles were asked for: a name that is nowhere is not asked for again.
    asked: HashSet<String>,
    listed: bool,
    /// The one on the right, by id.
    open: Option<String>,
    body: Body,
    /// The file `body` was read from.
    at: find::At,
    /// Its file is only on a branch: nothing on this Mac to open.
    on_branch: bool,
    error: Option<SharedString>,
    /// Why the button did not open the file. Gone when the person leaves: the frame keeps the page.
    not_opened: Option<SharedString>,
    /// The store's artifact event count when the list was last read.
    seen: u64,
    _subs: Vec<Subscription>,
    _watch: Task<()>,
}

type Titles = HashMap<String, String>;

/// Between two looks at the open file: nothing says that an agent wrote it again.
const EVERY: Duration = Duration::from_secs(2);

fn task_title<'a>(a: &Artifact, data: &'a Data, archived: &'a Titles) -> &'a str {
    let live = data.node(&a.task_id).map(|n| &n.title);
    live.or_else(|| archived.get(&a.task_id))
        .map_or("", String::as_str)
}

impl ArtifactsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("搜标题和任务", "Search titles and tasks"))
        });
        let store = nav::store(cx);
        let scroll = ScrollHandle::new();
        let subs = vec![
            cx.observe(&store, |this, store, cx| {
                let n = store.read(cx).data().artifact_news();
                if n != this.seen {
                    this.seen = n;
                    Self::load(cx);
                }
                // A task archived meanwhile takes its name along.
                this.name_archived(cx);
            }),
            library::on_typing(&search, &scroll, cx),
            cx.subscribe(&nav::navigator(cx), |this, _, nav::Moved(to), cx| {
                if this.not_opened.take().is_some() {
                    cx.notify();
                }
                if *to == Route::Artifacts {
                    this.look(cx).detach();
                }
            }),
        ];
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let Ok(look) = this.update(cx, |this: &mut Self, cx| this.look(cx)) else {
                    return;
                };
                look.await;
            }
        });
        Self::load(cx);
        Self {
            search,
            scroll,
            article_scroll: ScrollHandle::new(),
            items: Vec::new(),
            archived: Titles::new(),
            asked: HashSet::new(),
            listed: false,
            open: None,
            body: Body::Reading,
            at: None,
            on_branch: false,
            error: None,
            not_opened: None,
            seen: store.read(cx).data().artifact_news(),
            _subs: subs,
            _watch: watch,
        }
    }

    fn load(cx: &mut Context<Self>) {
        let task =
            nav::store(cx)
                .read(cx)
                .call("artifact.list", &json!({}), &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            let reply = task.await.and_then(parse_list);
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(items) => this.set(outputs(items), cx),
                    Err(e) => this.error = Some(crate::views::problem::sentence(&e).into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set(&mut self, items: Vec<Artifact>, cx: &mut Context<Self>) {
        self.error = None;
        self.listed = true;
        let was = self.shown().cloned();
        self.items = items;
        // The open one stays, and what is being read with it, unless it changed or went away.
        if self.shown().is_none() {
            self.open = self.items.first().map(|a| a.id.clone());
            library::to_top(&self.article_scroll);
            self.at = None;
            self.body = Body::Reading;
        }
        if self.shown() != was.as_ref() {
            self.read(cx);
        }
        self.name_archived(cx);
    }

    /// Reads the open file again when it changed or went away since. Only while it is on screen.
    fn look(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let here = *nav::navigator(cx).read(cx).current() == Route::Artifacts;
        let Some((path, was)) = self.at.clone().filter(|_| here) else {
            return Task::ready(());
        };
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let now = cx.background_spawn(async move { stamp(&file) }).await;
            let _ = this.update(cx, |this, cx| {
                // Another one was opened meanwhile, or this one read.
                let same = this.at.as_ref().is_some_and(|at| *at == (path, was));
                if same && now != was {
                    this.read(cx);
                }
            });
        })
    }

    fn name_archived(&mut self, cx: &mut Context<Self>) {
        let store = nav::store(cx);
        let data = store.read(cx).data();
        let unnamed = self.items.iter().filter(|a| {
            task_title(a, data, &self.archived).is_empty() && !self.asked.contains(&a.task_id)
        });
        let unnamed: Vec<String> = unnamed.map(|a| a.task_id.clone()).collect();
        if unnamed.is_empty() {
            return;
        }
        self.asked.extend(unnamed);
        let params = json!({"depth": 32, "includeArchived": true, "maxText": 0});
        let store = nav::store(cx).read(cx);
        let tree = store.call("task.tree", &params, &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            // Without it the rows are as they were: no name.
            let Ok(tree) = tree.await else { return };
            let _ = this.update(cx, |this, cx| {
                let archived = parse(&tree).into_iter();
                let archived = archived.filter(|n| n.archived_at.is_some());
                this.archived = archived.map(|n| (n.id, n.title)).collect();
                cx.notify();
            });
        })
        .detach();
    }

    fn shown(&self) -> Option<&Artifact> {
        let open = self.open.as_deref()?;
        self.items.iter().find(|a| a.id == open)
    }

    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        if self.open.as_ref() != Some(&id) {
            self.open = Some(id);
            library::to_top(&self.article_scroll);
            self.not_opened = None;
            self.at = None;
            self.on_branch = false;
            self.body = Body::Reading;
        }
        // Again on a second click too: the file may have changed.
        self.read(cx);
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.shown() else {
            return;
        };
        let (id, open) = (a.id.clone(), open_of(a));
        let was = self.at.take();
        self.body = match open {
            Open::Url(_) => Body::Note(t!(
                "它在网上，点右上角打开。",
                "It is on the web; open it at the top right."
            )),
            Open::Wiki(_) => Body::Note(""),
            Open::Text(text) => Body::Text(Text::new(
                &prepare(&text).text,
                None,
                &self.article_scroll,
                cx,
            )),
            Open::File(made) => {
                let read = find::read(&made, cx);
                cx.spawn(async move |this, cx| {
                    let (got, at) = read.await;
                    let _ = this.update(cx, |this, cx| {
                        // Another one was opened meanwhile.
                        if this.open.as_ref() == Some(&id) {
                            // Away for a change of branch, it may come back.
                            let gone = got == Preview::Missing;
                            let away = was.filter(|_| gone).map(|(path, _)| (path, None));
                            this.at = at.or(away);
                            this.on_branch = matches!(got, Preview::OnBranch(_));
                            this.body = match got {
                                Preview::OnBranch(None) => Body::Note(t!(
                                    "它的工作目录已经清理了，文件在它的分支上。",
                                    "Its working folder was cleaned up; the file is on its branch."
                                )),
                                Preview::OnBranch(Some((md, dir))) | Preview::Text(md, dir) => {
                                    Body::Text(Text::new(&md, dir, &this.article_scroll, cx))
                                }
                                Preview::Elsewhere => Body::Note(t!(
                                    "这里显示不了它，点右上角打开。",
                                    "It cannot be shown here; open it at the top right."
                                )),
                                Preview::Empty => {
                                    Body::Note(t!("文件是空的。", "The file is empty."))
                                }
                                Preview::TooLong => Body::Note(t!(
                                    "文件超过 256 KB，点右上角打开。",
                                    "The file is over 256 KB; open it at the top right."
                                )),
                                Preview::Missing => Body::Note(t!(
                                    "文件已经不在了。",
                                    "The file is no longer there."
                                )),
                            };
                            cx.notify();
                        }
                    });
                })
                .detach();
                // What it was stays until it is read, or it would go away for a moment.
                return;
            }
        };
        self.on_branch = false;
    }

    fn go_to(&mut self, open: &Open, cx: &mut Context<Self>) {
        self.not_opened = None;
        cx.notify();
        match open {
            Open::Url(url) => cx.open_url(url),
            Open::File(made) => {
                let opened = open_path::open_made(made, cx);
                cx.spawn(async move |this, cx| {
                    let failed = opened.await.filter(|(_, tone)| *tone == Tone::Failed);
                    let _ = this.update(cx, |this, cx| {
                        this.not_opened = failed.map(|(text, _)| text.into());
                        cx.notify();
                    });
                })
                .detach();
            }
            Open::Wiki(_) | Open::Text(_) => {}
        }
    }

    fn found(&self, cx: &App) -> Vec<&Artifact> {
        let words = self.search.read(cx).value();
        let store = nav::store(cx);
        let data = store.read(cx).data();
        let named = |a: &&Artifact| matches(a, task_title(a, data, &self.archived), &words);
        self.items.iter().filter(named).collect()
    }

    fn list(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let store = nav::store(cx);
        let data = store.read(cx).data();
        let found = self.found(cx).into_iter();
        // Where work goes on in several repositories, each output says which one it came from.
        let places = repo::names(data.top_level());
        let sub = |a: &Artifact| {
            let title = task_title(a, data, &self.archived);
            match places.get(data.root_of(&a.task_id)) {
                Some(place) if !title.is_empty() => format!("{place} · {title}"),
                _ => title.to_owned(),
            }
        };
        let rows: Vec<_> = found
            .enumerate()
            .map(|(i, a)| {
                let line = Line {
                    kind: a.kind_label().into(),
                    when: shelves::when(&a.created_at),
                    title: a.name().to_owned().into(),
                    sub: Some(sub(a)).filter(|t| !t.is_empty()),
                    old: None,
                    open: self.open.as_ref() == Some(&a.id),
                };
                let id = a.id.clone();
                library::row(("output-row", i), &line, cx)
                    .test_support()
                    .aria_label(line.title.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
                    .into_any_element()
            })
            .collect();
        if !rows.is_empty() || !self.listed {
            return rows;
        }
        let none = if self.items.is_empty() {
            t!("还没有成品", "No outputs yet")
        } else {
            t!("没找到", "Not found")
        };
        vec![library::note(none, cx)]
    }

    fn article(&self, cx: &Context<Self>) -> AnyElement {
        let error = self.error.clone().map(|e| library::note(e, cx));
        let Some(a) = self.shown() else {
            let what = if self.listed && self.items.is_empty() {
                t!(
                    "任务做出来的文件会出现在这里：文档、图片、网页。",
                    "The files tasks make show here: documents, pictures, web pages."
                )
            } else {
                ""
            };
            return error.unwrap_or_else(|| library::note(what, cx));
        };
        let open = open_of(a);
        let label = match &open {
            Open::Url(_) => Some(t!("在浏览器里打开", "Open in the browser")),
            Open::File(_) if self.on_branch => None,
            Open::File(_) => Some(t!("打开文件", "Open the file")),
            Open::Wiki(_) | Open::Text(_) => None,
        };
        let button = label.map(|label| {
            parts::secondary("output-open", label, cx)
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| this.go_to(&open, cx)))
                .into_any_element()
        });
        let store = nav::store(cx);
        let data = store.read(cx).data();
        let mut meta = vec![
            a.kind_label().to_owned(),
            shelves::author(&a.created_by, data),
            shelves::when(&a.created_at),
        ];
        if a.state == "draft" {
            meta.push(t!("草稿", "draft").to_owned());
        }
        let body = match &self.body {
            Body::Reading => library::note(t!("读取中…", "Loading…"), cx),
            Body::Text(text) => text.draw(cx).into_any_element(),
            Body::Note(n) => gpui_kit::div()
                .id("output-note")
                .test_support()
                .aria_label(*n)
                .text_color(Tone::Muted.hsla(cx))
                .child(*n)
                .into_any_element(),
        };
        let role = t!("做出它的任务", "Made by this task");
        let task = if let Some(n) = data.node(&a.task_id) {
            Some(library::task_link(
                "output-task".into(),
                &n.id,
                n.title.clone(),
                role,
                cx,
            ))
        } else {
            let title = self.archived.get(&a.task_id);
            title.map(|title| {
                let title = tf!("{title}（已归档）", "{title} (archived)");
                library::link(
                    "output-task".into(),
                    title,
                    role,
                    None,
                    Some(Route::Archive),
                    cx,
                )
            })
        };
        let content = [
            error,
            Some(library::head(a.name(), meta.join(" · "), button, cx)),
            self.not_opened.clone().map(|e| {
                gpui_kit::div()
                    .id("output-not-opened")
                    .test_support()
                    .aria_label(e.clone())
                    .text_color(Tone::Failed.hsla(cx))
                    .child(e)
                    .into_any_element()
            }),
            Some(body),
            library::related(task.into_iter().collect(), cx),
        ];
        library::article(&a.id, content.into_iter().flatten())
    }
}

impl Render for ArtifactsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(cx);
        let article = self.article(cx);
        let frame = library::shelf(
            Shelf::Outputs,
            &self.search,
            Scrolls {
                list: &self.scroll,
                article: &self.article_scroll,
            },
            list,
            article,
            window,
            cx,
        );
        let ids = self.found(cx).into_iter().map(|a| a.id.clone());
        let ids: Vec<_> = ids.collect();
        let page = cx.weak_entity();
        let rows = Rows {
            len: ids.len(),
            open: ids.iter().position(|id| self.open.as_ref() == Some(id)),
            go: move |i: usize, cx: &mut App| {
                if let Some(id) = ids.get(i).cloned() {
                    let _ = page.update(cx, |p, cx| p.select(id, cx));
                }
            },
        };
        keys(frame, &self.search, &self.scroll, rows, cx).id("artifacts")
    }
}
