//! The changes by subtask inside the code tab: whose files stand where, and reading each
//! subtask's own change, its PR and what its agent said of it. Part of [`super::CodeView`].

use std::collections::{HashMap, HashSet};

use gpui_kit::App;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;

use super::super::boilerplate::Roll;
use super::super::model::{ChangedFile, DiffResult, Row, rows};
use super::super::review::counts;
use super::super::sections::{Head, Pr, Section, first_sentence, sections};
use super::super::stack::key;
use super::super::test_files::ListChoice;
use super::CodeView;
use crate::app::nav;
use crate::t;
use crate::ui::parts;
use crate::views::Call;
use crate::views::result::model::{replies, result_call};
use crate::views::task::prs::{self, Act, Look, Prs};

/// What was read about the subtasks.
#[derive(Default)]
pub(super) struct Parts {
    /// Whose own change was read, and what the main task's branch was then.
    read: HashMap<String, Option<String>>,
    prs: Prs,
    said: HashMap<String, String>,
    /// Whether the tests of a finished task passed, and what its branch was then.
    pub(super) tested: HashMap<String, (Option<String>, bool)>,
}

/// A run of rows in the list: a section, or all of it when there are none.
pub(in crate::views::code) struct Listed {
    pub task: String,
    /// Whose diff the files are from.
    pub from: String,
    pub head: Option<Head>,
    pub rows: Vec<Row>,
    /// The boilerplate among its files, and the line that stands for it.
    pub rolled: Vec<Row>,
    pub roll: Roll,
    /// The files that are ticked as read.
    pub seen: HashSet<String>,
    /// How many comments each file has that are not done with.
    pub comments: HashMap<String, usize>,
}

pub(super) fn by_folder(cx: &App) -> bool {
    cx.try_global::<ListChoice>()
        .is_some_and(ListChoice::by_folder)
}

impl CodeView {
    /// The subtasks that can have a section, in the task's own order.
    fn children(&self, cx: &App) -> Vec<String> {
        let data = nav::store(cx).read(cx).data();
        data.children(&self.task_id).map(|n| n.id.clone()).collect()
    }

    fn sections(&self, cx: &App) -> Vec<Section> {
        match self.state.diff(&self.task_id) {
            Some(d) if !self.is_plain() => sections(&self.task_id, d, &self.children(cx), &|id| {
                self.state.diff(id)
            }),
            _ => Vec::new(),
        }
    }

    /// The list as it is on screen, with the boilerplate of each section apart.
    pub(in crate::views::code) fn listed(&self, cx: &App) -> Vec<Listed> {
        let sections = if by_folder(cx) {
            Vec::new()
        } else {
            self.sections(cx)
        };
        if sections.is_empty() {
            let mut all = Listed {
                task: self.task_id.clone(),
                from: self.task_id.clone(),
                head: None,
                rows: self.rows(),
                rolled: Vec::new(),
                roll: Roll::default(),
                seen: self.seen_in(&self.task_id, cx),
                comments: self.commented(cx),
            };
            self.roll_up(std::slice::from_mut(&mut all), cx);
            return vec![all];
        }
        let mut main = self.commented(cx);
        let mut out: Vec<Listed> = Vec::new();
        // From the last: what was said on the main task counts at a file's last change.
        for s in sections.into_iter().rev() {
            let mut comments = if s.task == self.task_id {
                HashMap::new()
            } else {
                let notes = self.all.stack.read(cx).notes_of(&s.task).read(cx);
                counts(notes.threads(), notes.drafts(cx))
            };
            for f in &s.files {
                if let Some(n) = main.remove(&f.path) {
                    *comments.entry(f.path.clone()).or_default() += n;
                }
            }
            let head = self.head(&s, cx);
            let rows = rows(&DiffResult {
                task_id: s.task.clone(),
                files: s.files,
                ..DiffResult::default()
            });
            if !rows.is_empty() {
                out.push(Listed {
                    seen: self.seen_in(&s.task, cx),
                    task: s.task,
                    from: s.from,
                    head: Some(head),
                    rows,
                    rolled: Vec::new(),
                    roll: Roll::default(),
                    comments,
                });
            }
        }
        out.reverse();
        self.roll_up(&mut out, cx);
        // The subtasks not merged yet come last, as they do in the plain list.
        let waiting = self.rows().into_iter();
        if let Some(last) = out.last_mut() {
            last.rows
                .extend(waiting.filter(|r| matches!(r, Row::Pending { .. })));
        }
        out
    }

    fn seen_in(&self, task: &str, cx: &App) -> HashSet<String> {
        let stack = self.all.stack.read(cx);
        let of = |f: &&ChangedFile| stack.seen(&key(task, &f.path));
        let files = |d: &DiffResult| d.files.iter().filter(of).map(|f| f.path.clone()).collect();
        let d = self
            .state
            .diff(task)
            .or_else(|| self.state.diff(&self.task_id));
        d.map(files).unwrap_or_default()
    }

    fn head(&self, s: &Section, cx: &App) -> Head {
        let own = Prs {
            items: (self.parts.prs.items.iter())
                .filter(|p| p.task_id == s.task)
                .cloned()
                .collect(),
            failed: Vec::new(),
        };
        let pr = prs::rows(&own, &s.task, &|_| None, &Look::default(), 0)
            .into_iter()
            .find_map(|r| match r.act {
                Act::Open(url) => Some(Pr {
                    number: format!("#{}", r.number?),
                    url,
                    shape: r.shape,
                    colour: r.colour,
                }),
                _ => None,
            });
        let data = nav::store(cx).read(cx).data();
        let title = if s.task == self.task_id {
            t!("不属于哪个子任务的改动", "Changed outside the subtasks").to_owned()
        } else {
            data.node(&s.task)
                .map(|n| n.title.clone())
                .unwrap_or_default()
        };
        Head {
            title,
            pr,
            said: self.parts.said.get(&s.task).cloned(),
        }
    }

    /// Reads each subtask's own change, once for each state of the branch they are merged into, and
    /// what their titles say of them. A main task has up to a dozen.
    pub(super) fn ask_parts(&mut self, cx: &mut Context<Self>) {
        self.ask_tested(cx);
        let sections = self.sections(cx);
        if sections.is_empty() || by_folder(cx) {
            return;
        }
        let head = self.state.diff(&self.task_id).and_then(|d| d.head.clone());
        for s in &sections {
            if s.task == self.task_id || self.parts.read.get(&s.task) == Some(&head) {
                continue;
            }
            self.parts.read.insert(s.task.clone(), head.clone());
            let (main, child) = (self.task_id.clone(), s.task.clone());
            Self::ask_page(&s.task, cx, move |this, reply, cx| {
                this.state.on_diff(&child, reply);
                if this.task_id == main {
                    this.ask_tested(cx);
                    this.feed(cx);
                }
            });
        }
        let task = self.task_id.clone();
        self.read_about(&prs::fetch(&task), cx, |this, v| {
            this.parts.prs = prs::read(v);
        });
        self.read_about(&result_call(&task), cx, |this, v| {
            let said = replies(v).subtasks.into_iter();
            let said = said.filter_map(|r| Some((r.task_id, first_sentence(&r.text)?)));
            this.parts.said = said.collect();
        });
    }

    fn read_about(
        &self,
        call: &crate::views::task::menu::calls::Call,
        cx: &mut Context<Self>,
        keep: impl FnOnce(&mut Self, &serde_json::Value) + 'static,
    ) {
        let task = self.task_id.clone();
        let call = Call::new(call.method, call.params.clone());
        Self::send(&call, cx, move |this, reply, cx| {
            // A title without them is still a title.
            if let Ok(v) = reply
                && this.task_id == task
            {
                keep(this, &v);
                this.feed(cx);
            }
        });
    }

    /// 按子任务 / 按文件夹, where the subtasks tell the files apart.
    pub(super) fn group_switch(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.sections(cx).is_empty() {
            return None;
        }
        let folders = by_folder(cx);
        let choice = |id: &'static str, label: &'static str, on: bool| {
            parts::choice(id, label, folders == on, cx)
                .small()
                .on_click(cx.listener(move |this, _, _, cx| this.group(on, cx)))
        };
        Some(
            h_flex()
                .gap_1()
                .child(choice("code-by-task", t!("按子任务", "By subtask"), false))
                .child(choice("code-by-folder", t!("按文件夹", "By folder"), true)),
        )
    }

    fn group(&mut self, folders: bool, cx: &mut Context<Self>) {
        cx.default_global::<ListChoice>().set_by_folder(folders);
        self.ask_parts(cx);
        self.feed(cx);
        if let Some(path) = self.selected.clone() {
            self.go(&path, cx);
        }
    }
}
