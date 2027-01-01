//! 收起样板代码: which files of each section fold into one line, and the switch for it. Part of
//! [`super::CodeView`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::App;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use serde_json::json;

use super::super::boilerplate::{kind, runs_tests};
use super::super::model::{ChangedFile, Row};
use super::super::test_files::ListChoice;
use super::CodeView;
use super::sections::Listed;
use crate::app::nav;
use crate::t;
use crate::views::Call;
use crate::views::check::commands::{State, checks};

fn folds(cx: &App) -> bool {
    cx.try_global::<ListChoice>()
        .is_none_or(ListChoice::folds_boilerplate)
}

impl CodeView {
    /// Takes the boilerplate out of each section's rows. A file with comments or with something to
    /// read first stays, or that would go unseen; and so does everything when there is nothing else to read.
    pub(super) fn roll_up(&self, parts: &mut [Listed], cx: &App) {
        if !folds(cx) || self.is_plain() {
            return;
        }
        let main = self.state.diff(&self.task_id);
        let tasks: HashSet<String> = parts.iter().map(|p| p.task.clone()).collect();
        // One from deeper down, or by folder, is wherever its file is.
        let first = |task: &str, path: &str| {
            let here = |id: &String| id == task || !tasks.contains(id);
            main.is_some_and(|d| {
                let mut all = d.choices.iter();
                all.any(|c| c.path == path && here(&c.task_id))
            })
        };
        let mut found = Vec::new();
        let mut other = false;
        for part in parts.iter() {
            let Some(d) = self.state.diff(&part.from) else {
                return;
            };
            let texts = d.patches.iter().flatten();
            let texts: HashMap<&str, &Arc<str>> =
                texts.map(|p| (p.path.as_str(), &p.patch)).collect();
            let files: HashMap<&str, &ChangedFile> =
                d.files.iter().map(|f| (f.path.as_str(), f)).collect();
            let of = |row: &Row| {
                let Row::File { path, .. } = row else {
                    return None;
                };
                let kind = kind(path, texts.get(path.as_str()).map(|t| &***t))?;
                let file = *files.get(path.as_str())?;
                let shown = part.comments.contains_key(path) || first(&part.task, path);
                (!shown).then_some((kind, file))
            };
            let kinds: Vec<_> = part.rows.iter().map(of).collect();
            let read =
                |(row, kind): (&Row, &Option<_>)| matches!(row, Row::File { .. }) && kind.is_none();
            other |= part.rows.iter().zip(&kinds).any(read);
            found.push(
                kinds
                    .into_iter()
                    .map(|k| k.map(|(kind, file)| (kind, file.clone())))
                    .collect::<Vec<_>>(),
            );
        }
        if !other {
            return;
        }
        for (part, kinds) in parts.iter_mut().zip(found) {
            part.roll.passed = self
                .parts
                .tested
                .get(&part.task)
                .is_some_and(|(_, passed)| *passed);
            for (row, kind) in std::mem::take(&mut part.rows).into_iter().zip(kinds) {
                if let Some((kind, file)) = kind {
                    part.roll.add(kind, &file);
                    part.rolled.push(row);
                } else {
                    part.rows.push(row);
                }
            }
        }
    }

    /// Asks once for each state of a finished task whether its tests passed: what ran before its last
    /// check. Most subtasks are not checked by themselves, and their line then says nothing of it.
    pub(super) fn ask_tested(&mut self, cx: &mut Context<Self>) {
        let data = nav::store(cx).read(cx).data();
        let done = |id: &str| {
            data.node(id).is_some_and(|n| {
                n.display_state == "done"
                    && n.verdict
                        .as_ref()
                        .is_some_and(|v| v.stage == "verifier" && v.result == "pass")
            })
        };
        let asks: Vec<(String, Option<String>)> = (self.listed(cx).into_iter())
            .filter(|p| p.roll.has_tests() && done(&p.task))
            .map(|p| {
                let head = self.state.diff(&p.from).and_then(|d| d.head.clone());
                (p.task, head)
            })
            .filter(|(task, head)| self.parts.tested.get(task).is_none_or(|(at, _)| at != head))
            .collect();
        for (task, head) in asks {
            self.parts.tested.insert(task.clone(), (head, false));
            let call = Call::new("verdict.list", json!({ "taskId": task }));
            Self::send(&call, cx, move |_, reply, cx| {
                let run = reply.ok().and_then(|v| {
                    let newest = v["items"].as_array()?.first()?;
                    Some(newest["verifierRunId"].as_str()?.to_owned())
                });
                let Some(run) = run else { return };
                let call = Call::new("verdict.checks", json!({ "taskId": task, "runId": run }));
                Self::send(&call, cx, move |this, reply, cx| {
                    let ran = checks(&reply).unwrap_or_default();
                    let mut tests = ran.iter().filter(|c| runs_tests(&c.command)).peekable();
                    let passed = tests.peek().is_some() && tests.all(|c| c.state == State::Passed);
                    if let Some(of) = this.parts.tested.get_mut(&task).filter(|_| passed) {
                        of.1 = true;
                        this.feed(cx);
                    }
                });
            });
        }
    }

    /// Nothing without boilerplate among the changes.
    pub(super) fn boilerplate_switch(&self, cx: &Context<Self>) -> Option<Switch> {
        let d = self.state.diff(&self.task_id)?;
        let text = |path: &str| {
            let mut all = d.patches.iter().flatten();
            all.find(|p| p.path == path).map(|p| &*p.patch)
        };
        if !(d.files.iter()).any(|f| kind(&f.path, text(&f.path)).is_some()) {
            return None;
        }
        Some(
            Switch::new("code-boilerplate")
                .small()
                .checked(folds(cx))
                .label(t!("收起样板代码", "Fold boilerplate"))
                .on_click(cx.listener(|this, on: &bool, _, cx| {
                    cx.default_global::<ListChoice>().fold_boilerplate(*on);
                    this.ask_tested(cx);
                    this.feed(cx);
                })),
        )
    }
}
