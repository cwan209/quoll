//! "在编辑器中打开代码" (Luke 12/21): a task's code in the person's editor or IDE, as a copy in which
//! the task's whole change is uncommitted (`code.copy`, Luke 12/30), so that the editor marks it; or
//! the task's own folder (`code.dir`: the live worktree, a no-repo tree's folder, else the repository
//! checkout). The daemon says where that is; `captain_client::editor` picks the editor (`editor` in config.json, else the first
//! one found on this Mac, else `open`) and starts it, as `capi task open` does. The task menu, the
//! task page's tab bar and the code tab's diff all come here.

use serde::Deserialize;

use crate::{t, tf};

/// Which code to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The change, in a copy. Finder marks nothing in one: without an editor it is [`What::Folder`].
    Change,
    /// Where the agent works: what the person edits there is the task's.
    Folder,
}

/// `code.dir`'s and `code.copy`'s answer.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Dir {
    pub path: String,
    /// `copy`, `worktree`, `plain` or `repo`.
    pub kind: String,
    /// Set for `repo` with a task: why it is not the task's own worktree.
    pub note: Option<String>,
    /// For a `copy`: the files changed in it.
    pub files: usize,
    /// Subtasks whose work is not in the copy yet.
    pub pending: usize,
    /// An older copy that stays, for the person edited it.
    pub edited: Option<String>,
}

/// An editor's name for people. macOS `open` is no editor's name (Mac mini 12/21: "已在 open
/// 打开"): say what it does.
#[must_use]
pub fn shown_name(label: &str) -> &str {
    if label == "open" {
        t!(
            "系统默认程序（文件夹在访达）",
            "the system default app (Finder for a folder)"
        )
    } else {
        label
    }
}

/// The notice after the editor started.
#[must_use]
pub fn opened(label: &str, detected: bool, dir: &Dir, line_lost: bool) -> String {
    let label = shown_name(label);
    let mut s = if dir.kind == "repo" {
        tf!(
            "已在 {label} 打开仓库目录（{}）",
            "Opened the repository folder in {label} ({})",
            why_repo(dir)
        )
    } else if dir.kind == "copy" {
        copied(label, dir)
    } else {
        tf!("已在 {label} 打开", "Opened in {label}")
    };
    if line_lost {
        s.push_str(t!("；它不支持跳到某一行", "; it can't jump to a line"));
    }
    if detected {
        s.push_str(t!(
            "。想换编辑器：在 config.json 里设 editor（如 \"goland\"、\"code\"、\"cursor\"）",
            ". To choose another: set editor in config.json (e.g. \"goland\", \"code\", \"cursor\")"
        ));
    }
    s
}

/// The copy is not where the task works: said each time, for an edit there would be lost on it.
fn copied(label: &str, dir: &Dir) -> String {
    let mut s = tf!(
        "已在 {label} 打开副本，{} 个文件有改动；在里面改不影响任务",
        "Opened a copy in {label}, {} files changed; edits there don't reach the task",
        dir.files
    );
    if dir.pending > 0 {
        s.push_str(&tf!(
            "。还有 {} 个子任务的改动不在里面",
            ". The work of {} subtasks is not in it yet",
            dir.pending
        ));
    }
    if let Some(old) = &dir.edited {
        s.push_str(&tf!(
            "。你改过的旧副本还在 {old}",
            ". The older copy you edited is still in {old}"
        ));
    }
    s
}

/// While the copy is made, which takes a while in a large repository.
#[must_use]
pub fn opening() -> &'static str {
    t!("正在打开…", "Opening…")
}

/// Why the folder is the checkout, in the app's language: the daemon's note is English.
fn why_repo(dir: &Dir) -> String {
    match dir.note.as_deref() {
        Some(n) if n.contains("not run yet") => {
            t!("任务还没跑过", "the task hasn't run yet").to_owned()
        }
        Some(n) => n.rsplit_once("on branch ").map_or_else(
            || t!("任务的工作区已清理", "the task's worktree was cleaned up").to_owned(),
            |(_, branch)| {
                tf!(
                    "工作区已清理，改动在分支 {branch}",
                    "its worktree was cleaned up; its work is on branch {branch}"
                )
            },
        ),
        None => t!("没有指定任务", "no task").to_owned(),
    }
}

/// Nothing to open with (not macOS and nothing chosen).
#[must_use]
pub fn no_editor(path: &str) -> String {
    tf!(
        "找不到编辑器：在 config.json 里设 editor（如 \"code\"）。代码在 {path}",
        "No editor found: set editor in config.json (e.g. \"code\"). The code is in {path}"
    )
}

/// The first line a patch adds or changes in the new file, for opening a file "at the change".
#[must_use]
pub fn first_changed_line(patch: &str) -> Option<u32> {
    let mut line: Option<u32> = None;
    for l in patch.lines() {
        if let Some(rest) = l.strip_prefix("@@ ") {
            // `@@ -a,b +c,d @@`: the hunk starts at new line c.
            line = rest
                .split_whitespace()
                .find_map(|w| w.strip_prefix('+'))
                .and_then(|c| c.split(',').next())
                .and_then(|c| c.parse().ok());
            continue;
        }
        let Some(n) = line else { continue };
        match l.chars().next() {
            Some('+') if !l.starts_with("+++") => return Some(n.max(1)),
            Some('-') if !l.starts_with("---") => return Some(n.max(1)),
            Some(' ') => line = Some(n + 1),
            _ => {}
        }
    }
    None
}

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub use gui::open;

#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod gui {
    use captain_client::editor::{self, Goto, Target};
    use captain_client::{CallOptions, Env};
    use gpui_kit::{App, Entity, Task};
    use serde_json::json;

    use super::{Dir, What, no_editor, opened};
    use crate::store::Store;
    use crate::tf;
    use crate::ui::launch::{Job, launcher};
    use crate::ui::tone::Tone;

    /// Opens task `task_id`'s code, or `file` in it at `line`. Resolves to the notice to show.
    pub fn open(
        store: &Entity<Store>,
        task_id: &str,
        what: What,
        file: Option<String>,
        line: Option<u32>,
        cx: &mut App,
    ) -> Task<(String, Tone)> {
        let ed = editor::for_env(&Env::from_process());
        let marks = ed.as_ref().is_some_and(|e| e.goto != Goto::Open);
        let method = match what {
            What::Change if marks => "code.copy",
            _ => "code.dir",
        };
        let params = json!({"taskId": task_id});
        let call = store.update(cx, |s, cx| {
            s.call(method, &params, &CallOptions::default(), cx)
        });
        let launcher = launcher(cx);
        cx.spawn(async move |_| {
            let dir: Dir = match call.await.map(serde_json::from_value) {
                Ok(Ok(d)) => d,
                Ok(Err(e)) => return (format!("{method}: {e}"), Tone::Failed),
                Err(e) => return (crate::views::failed(super::label(), &e), Tone::Failed),
            };
            let Some(ed) = ed else {
                return (no_editor(&dir.path), Tone::Failed);
            };
            let target = Target {
                dir: dir.path.clone().into(),
                file,
                line,
            };
            match launcher.run(&Job::Code(ed.clone(), target.clone())) {
                Ok(()) => {
                    let lost = target.line.is_some() && !ed.jumps_to_line();
                    (opened(&ed.label, ed.detected, &dir, lost), Tone::Muted)
                }
                Err(e) => (
                    tf!(
                        "{} 启动不了（{e}）：在 config.json 里把 editor 设成装了的编辑器",
                        "Could not start {} ({e}): set editor in config.json to one you have",
                        ed.program.display()
                    ),
                    Tone::Failed,
                ),
            }
        })
    }
}

/// What a failure names, as `views::failed` wants it.
#[must_use]
pub fn label() -> &'static str {
    t!("在编辑器中打开", "Open in editor")
}

#[cfg(test)]
mod tests;
