//! What a finished task made, named in the news that it is done, so that Quoll shows the thing itself
//! (Luke 12/31: does it "report with the output?"). It said "the page is ready", and the person had to
//! open the task to see one; where the pictures of a page lie only the daemon knows.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use captain_core::domains::tasks::TaskTreeParams;
use captain_core::{Core, Run, RunListParams, RunPurpose, RunRole};
use captain_protocol::CaptainError;

use super::Captain;
use super::reviewed::done_before;
use crate::clock::ms_from_iso;
use crate::domains::code::service::{Code, DiffParams, DirParams, FileStatus, TreeParams};

/// Of each kind; Quoll shows one.
const MOST: usize = 3;

/// Of a tree, the tasks looked at.
const MOST_TASKS: usize = 30;

/// Folders with what a product ships, what its tests read and what tools leave behind.
const NOT_SHOWN: [&str; 17] = [
    "public",
    "assets",
    "static",
    "images",
    "img",
    "icons",
    "resources",
    "test",
    "tests",
    "__tests__",
    "fixtures",
    "__fixtures__",
    "testdata",
    "node_modules",
    "__pycache__",
    "target",
    "venv",
];

/// What a person opens to look at, the likeliest first; `None` for code and data.
fn rank(path: &str) -> Option<u8> {
    let end = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match end.as_str() {
        "mp4" | "mov" => Some(0),
        "html" | "htm" | "pdf" | "docx" | "pptx" | "xlsx" => Some(1),
        "md" => Some(2),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some(3),
        "csv" => Some(4),
        _ => None,
    }
}

fn written(path: &Path) -> Option<SystemTime> {
    let meta = std::fs::metadata(path).ok()?;
    meta.is_file().then(|| meta.modified().ok()).flatten()
}

/// Of `names` in `dir`, what to show, written after `since`.
fn to_show(dir: &Path, names: &[String], since: SystemTime) -> Vec<PathBuf> {
    let hidden = |p: &str| {
        p.split('/')
            .any(|part| part.starts_with('.') || NOT_SHOWN.contains(&part))
    };
    let mut found: Vec<(u8, std::cmp::Reverse<SystemTime>, PathBuf)> = names
        .iter()
        .filter(|n| !hidden(n))
        .filter_map(|n| {
            let path = dir.join(n);
            let at = written(&path).filter(|at| *at > since)?;
            Some((rank(n)?, std::cmp::Reverse(at), path))
        })
        .collect();
    found.sort();
    found.truncate(MOST);
    found.into_iter().map(|f| f.2).collect()
}

struct Shot {
    /// Of `capi browser check`: the page as it loads, from its top.
    whole: bool,
    at: SystemTime,
    path: PathBuf,
}

/// A picture of a page at a desktop's width. `check` names one `<tab>-1280x900-<part>-<time>.png`.
fn shot(path: PathBuf) -> Option<Shot> {
    let name = path.file_name()?.to_str()?;
    if path.extension()? != "png" {
        return None;
    }
    let mut words = name.split('-').skip(1);
    let sized = words.next().and_then(|w| {
        let (width, height) = w.split_once('x')?;
        Some((width.parse().ok()?, height.parse().ok()?))
    });
    // A long page is in several; its top is what a visitor sees first.
    if sized.is_some() && words.next() != Some("1") {
        return None;
    }
    let (width, height): (u32, u32) = match sized {
        Some(size) => size,
        None => png_size(&path)?,
    };
    let phone = width < 800 && width < height;
    let at = written(&path)?;
    (!phone).then_some(Shot {
        whole: sized.is_some(),
        at,
        path,
    })
}

fn png_size(path: &Path) -> Option<(u32, u32)> {
    let mut head = [0_u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    let number = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
    Some((number(16)?, number(20)?))
}

/// The last picture of a page as it loads, and one taken later, best first.
fn pictures(home: &Path, runs: &[String], since: SystemTime) -> Vec<PathBuf> {
    let dir = home.join("artifacts").join("browser").join("shots");
    let files = runs
        .iter()
        .filter_map(|run| std::fs::read_dir(dir.join(run)).ok())
        .flatten();
    let mut shots: Vec<Shot> = files
        .filter_map(|f| shot(f.ok()?.path()))
        .filter(|s| s.at > since)
        .collect();
    shots.sort_by_key(|s| std::cmp::Reverse(s.at));
    let whole = shots.iter().position(|s| s.whole);
    let last = (whole != Some(0)).then_some(0);
    let best = whole.into_iter().chain(last);
    best.filter_map(|i| Some(shots.get(i)?.path.clone()))
        .collect()
}

/// The last picture an agent kept on one of `tasks` to prove its work (`capi browser evidence`): it chose
/// the moment, such as the search with its result, which a picture in passing shows by luck.
fn proof(home: &Path, tasks: &[String], since: SystemTime) -> Option<PathBuf> {
    let dir = home.join("artifacts").join("browser");
    let kept = tasks
        .iter()
        .filter_map(|task| std::fs::read_dir(dir.join(task)).ok())
        .flatten()
        .filter_map(|f| shot(f.ok()?.path()))
        .filter(|s| s.at > since);
    kept.max_by_key(|s| s.at).map(|s| s.path)
}

/// Of the task and those below it: the tasks, and the runs that saw the finished thing. A leader and a plan check look
/// at drawings of it, and of an eval's runs only the one the person picked was taken.
fn saw_it(c: &Core, task_id: &str) -> Result<(Vec<String>, Vec<String>), CaptainError> {
    let tree = c.task_tree(&TaskTreeParams {
        root_id: Some(task_id.to_owned()),
        ..TaskTreeParams::default()
    })?;
    let (mut tasks, mut out) = (Vec::new(), Vec::new());
    for t in tree.nodes.iter().map(|n| &n.task).take(MOST_TASKS) {
        let runs = c.run_list(&RunListParams {
            task_id: Some(t.id.clone()),
            ..RunListParams::default()
        })?;
        let saw = |r: &Run| {
            matches!(r.role, RunRole::Worker | RunRole::Verifier)
                && r.purpose != Some(RunPurpose::PlanCheck)
                && (r.trial_id.is_none() || t.picked_run_id.as_ref() == Some(&r.id))
        };
        out.extend(runs.items.into_iter().filter(saw).map(|r| r.id));
        tasks.push(t.id.clone());
    }
    Ok((tasks, out))
}

/// The folder a task worked in, and the files it added there.
async fn files_of(code: &Code, task_id: &str) -> Result<(PathBuf, Vec<String>), CaptainError> {
    let dir = code
        .dir(&DirParams {
            task_id: Some(task_id.to_owned()),
        })
        .await?;
    let names = if dir.kind == "plain" {
        let all = TreeParams {
            task_id: Some(task_id.to_owned()),
            prefix: None,
        };
        code.tree(&all).await?.files
    } else {
        let list = DiffParams {
            task_id: task_id.to_owned(),
            max_bytes: Some(1),
            ..DiffParams::default()
        };
        let added = |s: FileStatus| matches!(s, FileStatus::Added | FileStatus::Untracked);
        let files = code.diff(&list).await?.files.into_iter();
        files.filter(|f| added(f.status)).map(|f| f.path).collect()
    };
    Ok((dir.path.into(), names))
}

fn words(
    proof: Option<&PathBuf>,
    pictures: &[PathBuf],
    files: &[PathBuf],
    dir: Option<&Path>,
) -> String {
    if proof.is_none() && pictures.is_empty() && files.is_empty() {
        return String::new();
    }
    let line = |what: &str, p: &PathBuf| format!("\n- {what}: {}", p.display());
    // Taken for the whole page, the days below its edge "were missing", and an agent was sent to add them
    // (real Claude, 12/31).
    let top = "picture of the top of a page (what stands lower is not in it, and not missing)";
    let kept = "picture an agent kept as proof, the likeliest to show what was asked for (only a part of the page; the rest is not missing)";
    let proof = proof.into_iter().map(|p| line(kept, p));
    let pictures = pictures.iter().map(|p| line(top, p));
    let lines: String = proof
        .chain(pictures)
        .chain(files.iter().map(|p| line("file", p)))
        .collect();
    let dir = dir.map_or_else(String::new, |d| {
        format!("\nIts folder, to start a page from: {}", d.display())
    });
    format!(
        "\nWhat it left that can be shown (show the one thing the person asked for, if it is among them):{lines}{dir}"
    )
}

impl Captain {
    /// For the news that a task is done; empty when it left nothing to look at. A subtask's PR goes into
    /// the list of PRs, which is sent anew each time.
    pub(super) async fn output_of(&self, task_id: &str) -> String {
        let found = self.store.query(|c| {
            let whole = c.task_row(task_id)?.parent_id.is_none();
            Ok(if whole {
                Some((saw_it(c, task_id)?, done_before(c, task_id)?))
            } else {
                None
            })
        });
        let ((tasks, runs), before) = match found {
            Ok(Some(found)) => found,
            Ok(None) => return String::new(),
            Err(e) => {
                tracing::warn!(task = task_id, error = %e, "what a task made not found");
                return String::new();
            }
        };
        // Done again, it is news of what came since.
        let since = ms_from_iso(&before).and_then(|ms| u64::try_from(ms).ok());
        let since = since.map_or(UNIX_EPOCH, |ms| UNIX_EPOCH + Duration::from_millis(ms));
        let proof = proof(&self.opts.home, &tasks, since);
        let pictures = pictures(&self.opts.home, &runs, since);
        let made = match self.done_news.code() {
            Some(code) => files_of(code, task_id).await.ok(),
            None => None,
        };
        let (dir, names) = made.unzip();
        let files = dir.as_ref().zip(names);
        let files = files.map_or_else(Vec::new, |(d, names)| to_show(d, &names, since));
        words(proof.as_ref(), &pictures, &files, dir.as_deref()) + &self.page_words(task_id).await
    }
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
