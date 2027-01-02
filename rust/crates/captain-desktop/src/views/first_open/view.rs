//! The page itself. What it runs (a sign-in, an install) runs in a terminal on the page: it is the
//! person's own, as the one on Home, and they see every word of it.

use std::path::PathBuf;
use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, PathPromptOptions, SharedString, Subscription, Task,
    TestSupportExt as _, Window, div, px, rems,
};
use serde_json::{Value, json};

use super::{Folder, Line, Mark, Setup, Step, folder_note, is_one_repo, parse};
use crate::app::nav;
use crate::store::start;
use crate::term::pane::{Connect, TermPane};
use crate::term::source::Source;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::captain::avatar::avatar;
use crate::views::captain::chat::Who;
use crate::views::problem::sentence;
use crate::{t, tf};

/// How often it looks whether a sign-in in its terminal is through: the person is in the browser.
const LOOK: Duration = Duration::from_secs(3);

struct Running {
    step: Step,
    pane: Entity<TermPane>,
    _ends: Subscription,
    _look: Task<()>,
}

#[allow(missing_debug_implementations)] // holds a terminal, which is not Debug
#[derive(Default)]
pub struct FirstOpen {
    setup: Option<Setup>,
    asked: bool,
    picked: Option<String>,
    running: Option<Running>,
    starting: bool,
    error: Option<String>,
}

impl FirstOpen {
    /// Asks as soon as the daemon is there, once: nobody is sent back here while they work.
    #[must_use]
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = nav::store(cx);
        cx.observe(&store, |this, _, cx| this.look_once(cx))
            .detach();
        let mut this = Self::default();
        this.look_once(cx);
        this
    }

    fn look_once(&mut self, cx: &mut Context<Self>) {
        if !self.asked && nav::store(cx).read(cx).data().connected {
            self.asked = true;
            Self::look(cx);
        }
    }

    /// Whether the page stands in the place of the app.
    #[must_use]
    pub fn shows(&self) -> bool {
        self.setup.as_ref().is_some_and(|s| s.needed)
    }

    fn look(cx: &mut Context<Self>) {
        let opts = CallOptions::default();
        let reply = nav::store(cx)
            .read(cx)
            .call("setup.get", &json!({}), &opts, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await.and_then(parse);
            let _ = this.update(cx, |this, cx| {
                // A daemon from before 1.122 has no such page: the app opens as it did.
                if let Ok(setup) = reply
                    && !this.starting
                {
                    this.took(setup, cx);
                }
            });
        })
        .detach();
    }

    fn took(&mut self, setup: Setup, cx: &mut Context<Self>) {
        if self
            .running
            .as_ref()
            .is_some_and(|r| setup.done(&r.step.of))
        {
            self.running = None;
        }
        self.setup = Some(setup);
        cx.notify();
    }

    fn run(&mut self, step: &Step, window: &mut Window, cx: &mut Context<Self>) {
        let connect: Connect = if nav::store(cx).read(cx).is_live() {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
            // As in their own terminal: the profile knows where the programs are.
            let argv = [shell, "-lic".to_owned(), step.command.to_owned()];
            let home = std::env::var_os("HOME").map(PathBuf::from);
            Box::new(move |cols, rows| Source::shell(&argv, home, cols, rows))
        } else {
            Box::new(|_, _| Ok(Source::fed()))
        };
        let pane = cx.new(|cx| {
            let pane = TermPane::new(step.button.to_owned(), connect, cx);
            pane.shared.borrow_mut().own = true;
            pane
        });
        window.focus(&pane.read(cx).focus_handle().clone(), cx);
        let mut ended = false;
        let ends = cx.observe(&pane, move |_, pane, cx| {
            if !ended && pane.read(cx).ended() {
                ended = true;
                Self::look(cx);
            }
        });
        let look = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                if this.update(cx, |_, cx| Self::look(cx)).is_err() {
                    return;
                }
            }
        });
        self.running = Some(Running {
            step: step.clone(),
            pane,
            _ends: ends,
            _look: look,
        });
        cx.notify();
    }

    fn pick(cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("就用这个", "Use this folder").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(dir) = paths.first()
            {
                let dir = dir.display().to_string();
                let _ = this.update(cx, |this, cx| {
                    this.picked = Some(dir);
                    this.error = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn folder(&self) -> Option<(String, Option<usize>)> {
        let found = || self.setup.as_ref()?.folder();
        self.picked
            .clone()
            .map(|p| (p, None))
            .or_else(|| found().map(|f: &Folder| (f.path.clone(), Some(f.repos))))
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some((folder, _)) = self.folder() else {
            return;
        };
        self.starting = true;
        self.error = None;
        cx.notify();
        let store = nav::store(cx);
        let live = store.read(cx).is_live();
        let params: Value = json!({ "workspace": folder });
        let opts = CallOptions::default();
        let reply = store.read(cx).call("setup.choose", &params, &opts, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await.and_then(parse).map_err(|e| sentence(&e));
            let restart = reply.as_ref().is_ok_and(|s| s.restart) && live;
            let through = if restart {
                let again = || start::restart_daemon(&captain_client::Env::from_process());
                cx.background_spawn(async move { again() }).await
            } else {
                Ok(())
            };
            let _ = this.update(cx, |this, cx| {
                this.starting = false;
                match reply.and_then(|s| through.map(|()| s)) {
                    Ok(setup) => {
                        this.running = None;
                        this.took(setup, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, id: &str, line: &Line, cx: &Context<Self>) -> AnyElement {
        let button = line.step.clone().map(|step| {
            let name = SharedString::from(format!("first-{id}-do"));
            let busy = self
                .running
                .as_ref()
                .is_some_and(|r| r.step.of == step.of && !r.pane.read(cx).ended());
            parts::primary(name, step.button)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, window, cx| this.run(&step, window, cx)))
                .into_any_element()
        });
        row(id, line.mark, &line.title, &line.note, button, cx)
    }

    fn folder_line(&self, fixed: bool, cx: &Context<Self>) -> AnyElement {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let (mark, note) = match self.folder() {
            Some((path, _)) if !fixed && is_one_repo(&path) => (
                Mark::Doubt,
                tf!(
                    "{}：这是单个仓库，Quoll 就只能进这一个。选它的上一层",
                    "{}: this is one repository, and Quoll could reach no other. Choose the folder above it",
                    folder_note(&path, None, home.as_deref())
                ),
            ),
            Some((path, repos)) => (Mark::Done, folder_note(&path, repos, home.as_deref())),
            None => (
                Mark::Needed,
                t!(
                    "还没选，比如 ~/repos",
                    "Not chosen yet, for example ~/repos"
                )
                .to_owned(),
            ),
        };
        let button = (!fixed).then(|| {
            let button = if mark == Mark::Done {
                parts::secondary("first-folder-do", t!("换一个", "Change"), cx)
            } else {
                parts::primary("first-folder-do", t!("选文件夹", "Choose"))
            };
            button
                .on_click(cx.listener(|_, _, _, cx| Self::pick(cx)))
                .into_any_element()
        });
        row(
            "folder",
            mark,
            t!(
                "放所有仓库的文件夹",
                "The folder all your repositories are in"
            ),
            &note,
            button,
            cx,
        )
    }

    fn terminal(running: &Running, cx: &Context<Self>) -> AnyElement {
        v_flex()
            .id("first-terminal")
            .test_support()
            .h(px(260.))
            .rounded_lg()
            .border_1()
            .border_color(Tone::Border.hsla(cx))
            .overflow_hidden()
            .child(
                h_flex()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(running.step.command)
                    .child(
                        parts::dismiss("first-terminal-close", cx).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.running = None;
                                Self::look(cx);
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(div().flex_1().min_h_0().pl_2().child(running.pane.clone()))
            .into_any_element()
    }
}

/// One thing Quoll needs: how far it is, what it is, and the button that gets it.
fn row(
    id: &str,
    mark: Mark,
    title: &str,
    note: &str,
    button: Option<AnyElement>,
    cx: &Context<FirstOpen>,
) -> AnyElement {
    let (sign, tone) = match mark {
        Mark::Done => ("✓", Tone::Success),
        Mark::Needed => ("●", Tone::Waiting),
        Mark::Doubt => ("!", Tone::Caution),
    };
    h_flex()
        .id(SharedString::from(format!("first-{id}")))
        .test_support()
        .aria_label(SharedString::from(tf!(
            "{title}：{note}",
            "{title}: {note}"
        )))
        .px_4()
        .py_3()
        .gap_3()
        .child(div().w(px(16.)).text_color(tone.hsla(cx)).child(sign))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(Tone::Muted.hsla(cx))
                        .child(note.to_owned()),
                ),
        )
        .children(button)
        .into_any_element()
}

impl Render for FirstOpen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .id("first-open")
            .test_support()
            .size_full()
            .overflow_y_scroll();
        let Some(setup) = self.setup.clone() else {
            return page;
        };
        let border = Tone::Border.hsla(cx);
        let signed_in = setup.signed_in();
        let ready = signed_in && self.folder().is_some();
        let gaps = setup.gaps();
        let title = match gaps.first() {
            Some(l) => tf!("先登录 {}", "First, sign in to {}", l.title),
            None if !ready => t!(
                "先选放仓库的文件夹",
                "First, choose your repositories folder"
            )
            .to_owned(),
            None => t!("可以开始了", "Ready to start").to_owned(),
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        for (i, l) in gaps.iter().enumerate() {
            lines.push(self.line(&format!("agent-{i}"), l, cx));
        }
        lines.push(self.folder_line(setup.fixed, cx));
        let rows = lines.into_iter().enumerate().map(|(i, l)| {
            div()
                .when(i > 0, |d| d.border_t_1().border_color(border))
                .child(l)
        });
        let label = if self.starting {
            t!("正在开始…", "Starting…")
        } else if ready {
            t!("开始", "Start")
        } else if signed_in {
            t!("选好文件夹就能开始", "Choose a folder to start")
        } else {
            t!("登录后就能开始", "Sign in to start")
        };
        page.child(
            v_flex().w_full().items_center().px_4().py(rems(4.)).child(
                v_flex()
                    .w_full()
                    .max_w(rems(35.))
                    .gap_5()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(avatar(Who::Captain, 0, cx))
                            .child(
                                div()
                                    .id("first-title")
                                    .test_support()
                                    .aria_label(SharedString::from(title.clone()))
                                    .text_2xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            ),
                    )
                    .child(
                        v_flex()
                            .rounded_lg()
                            .border_1()
                            .border_color(border)
                            .bg(Tone::Surface.hsla(cx))
                            .children(rows),
                    )
                    .children(self.running.as_ref().map(|r| Self::terminal(r, cx)))
                    .child(div().text_sm().text_color(Tone::Muted.hsla(cx)).child(t!(
                        "Quoll 就待在这个文件夹里，里面的每个仓库它都能进。按“开始”，它和它的 agent 就能在这里改文件、跑命令，用的是你这台电脑上的权限。",
                        "Quoll lives in this folder and can reach every repository in it. With Start, it and its agents may change files and run commands here, with the rights you have on this computer."
                    )))
                    .children(self.error.clone().map(|e| {
                        div()
                            .id("first-error")
                            .test_support()
                            .aria_label(SharedString::from(e.clone()))
                            .text_sm()
                            .text_color(Tone::Failed.hsla(cx))
                            .child(e)
                    }))
                    .child(
                        parts::primary("first-start", label)
                            .w_full()
                            .disabled(!ready || self.starting)
                            .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                    ),
            ),
        )
    }
}
