//! How a page a task built looks: the pictures its agents took of it with `capi browser`. A site is
//! stopped when its agent hands over, so an address alone showed nobody what was made (real run,
//! 12/25). They lie in Quoll's home by run, on the machine the app runs on. Platform-free.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::model::{Data, unix_seconds};
use crate::views::task::menu::calls::Call;
use crate::views::task::shipped::Item;

/// Of a tree, the tasks looked at.
const MOST_TASKS: usize = 30;

/// Pictures kept within this time of the last one are of the same work, as it was handed over.
const TOGETHER: Duration = Duration::from_secs(120);

/// How wide all pictures side by side may be, as a multiple of their height: with more in the row
/// none can be read.
const ROW: f32 = 3.6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    pub file: PathBuf,
    pub width: usize,
    pub height: usize,
    pub at: SystemTime,
    /// Of `capi browser check`: the page as it loads, not in the middle of something.
    whole: bool,
}

/// The last picture at a desktop's width and at a phone's, and instead of them what was kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shots {
    /// What an agent kept to prove its work (`capi browser evidence`), oldest first. It chose the page
    /// and the moment; the last picture taken in passing was of another page (daily use, round 63).
    pub kept: Vec<Shot>,
    pub desktop: Option<Shot>,
    pub phone: Option<Shot>,
}

impl Shot {
    /// Its width as a multiple of its height.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // pixels of a picture
    pub fn shape(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Runs {
    items: Vec<Run>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Run {
    id: String,
    role: String,
    purpose: Option<String>,
}

/// `task` and those below it: the page is often a subtask's.
#[must_use]
pub fn tasks(data: &Data, task: &str) -> Vec<String> {
    let mut all = vec![task.to_owned()];
    let mut next = 0;
    while next < all.len() && all.len() < MOST_TASKS {
        let below: Vec<String> = data.children(&all[next]).map(|n| n.id.clone()).collect();
        all.extend(below);
        next += 1;
    }
    all.truncate(MOST_TASKS);
    all
}

#[must_use]
pub fn runs_call(task: &str) -> Call {
    Call::new("run.list", json!({ "taskId": task }), "")
}

/// The runs that saw the finished thing: a leader and a plan check look at drawings of it.
#[must_use]
pub fn runs(list: &Value) -> Vec<String> {
    let list: Runs = serde_json::from_value(list.clone()).unwrap_or_default();
    let saw = |r: &Run| {
        matches!(r.role.as_str(), "worker" | "verifier")
            && r.purpose.as_deref() != Some("plan_check")
    };
    let ids = list.items.into_iter().filter(saw).map(|r| r.id);
    // An id becomes a folder's name.
    ids.filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .collect()
}

/// A task whose pictures may be shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Took {
    pub task: String,
    /// Those that saw the finished thing.
    pub runs: Vec<String>,
    /// When it was last asked for something else. What was pictured before shows what the person
    /// no longer wants: a voucher with its last day, after they had said that none expires (real
    /// Claude, 1/1).
    pub since: Option<SystemTime>,
}

impl Took {
    /// Whether a picture of it lies in `home`.
    #[must_use]
    pub fn any(&self, home: &Path) -> bool {
        let dir = home.join("artifacts").join("browser");
        let shots = dir.join("shots");
        dir.join(&self.task).is_dir() || self.runs.iter().any(|r| shots.join(r).is_dir())
    }

    fn holds(&self, s: &Shot) -> bool {
        self.since.is_none_or(|since| s.at > since)
    }
}

/// When the brief or the criteria last changed for work that came after it, in the history of a
/// task. Words put right on a finished task change nothing that was made.
#[must_use]
pub fn asked_anew(items: &[Item]) -> Option<SystemTime> {
    let (mut done, mut noted, mut anew) = (false, None, None);
    for i in items.iter().filter(|i| i.kind == "task.updated") {
        let fields = || i.text.split("; ");
        if let Some((_, to)) = fields()
            .find_map(|f| f.strip_prefix("intent: "))
            .and_then(|f| f.split_once(" → "))
        {
            done = matches!(to, "done" | "cancelled");
        }
        if fields().any(|f| f.starts_with("brief: ") || f.starts_with("acceptance: ")) {
            noted = unix_seconds(&i.ts).and_then(|s| u64::try_from(s).ok());
        }
        if !done {
            anew = noted.take().or(anew);
        }
    }
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(anew?))
}

/// The last pictures kept on one of `tasks`.
fn kept(dir: &Path, tasks: &[Took]) -> Vec<Shot> {
    let of = |t: &Took| -> Vec<Shot> {
        let files = std::fs::read_dir(dir.join(&t.task)).into_iter().flatten();
        let shots = files.filter_map(|f| shot(f.ok()?.path()));
        shots.filter(|s| t.holds(s)).collect()
    };
    let last = |shots: &Vec<Shot>| shots.iter().map(|s| s.at).max();
    let Some(mut shots) = tasks.iter().map(of).max_by_key(last) else {
        return Vec::new();
    };
    shots.sort_by_key(|s| std::cmp::Reverse(s.at));
    let end = shots.first().map(|s| s.at);
    let mut wide = 0.;
    let mut row: Vec<Shot> = shots
        .into_iter()
        .take_while(|s| {
            let same = end.and_then(|end| end.duration_since(s.at).ok());
            let first = wide == 0.;
            wide += s.shape();
            same.is_some_and(|t| t <= TOGETHER) && (first || wide <= ROW)
        })
        .collect();
    row.reverse();
    row
}

/// Reads the pictures kept on `tasks`, or else those their runs took. Blocks.
#[must_use]
pub fn read(home: &Path, tasks: &[Took]) -> Shots {
    let dir = home.join("artifacts").join("browser");
    let mut out = Shots {
        kept: kept(&dir, tasks),
        ..Shots::default()
    };
    if !out.kept.is_empty() {
        return out;
    }
    let dir = dir.join("shots");
    let runs = tasks
        .iter()
        .flat_map(|t| t.runs.iter().map(move |r| (t, r)));
    for (took, run) in runs {
        for file in std::fs::read_dir(dir.join(run)).into_iter().flatten() {
            let shot = file.ok().and_then(|f| shot(f.path()));
            let Some(shot) = shot.filter(|s| took.holds(s)) else {
                continue;
            };
            let phone = shot.width * 4 < shot.height * 3;
            let place = if phone {
                &mut out.phone
            } else {
                &mut out.desktop
            };
            let newer = |old: &Shot| (shot.whole, shot.at) > (old.whole, old.at);
            if place.as_ref().is_none_or(newer) {
                *place = Some(shot);
            }
        }
    }
    out
}

fn shot(file: PathBuf) -> Option<Shot> {
    let name = file.file_name()?.to_str()?;
    if file.extension()? != "png" {
        return None;
    }
    let part = part(name);
    // A long page is in several; its top is what a visitor sees first.
    if part.is_some_and(|n| n != 1) {
        return None;
    }
    let at = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
    let size = imagesize::size(&file).ok()?;
    Some(Shot {
        whole: part.is_some(),
        width: size.width,
        height: size.height,
        at,
        file,
    })
}

/// Which part of the page, in the name `check` gives: `<tab>-1280x900-2-<time>.png`.
fn part(name: &str) -> Option<usize> {
    let words: Vec<&str> = name.split('-').collect();
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let sized = |w: &&str| {
        w.split_once('x')
            .is_some_and(|(a, b)| number(a) && number(b))
    };
    let at = words.iter().position(sized)?;
    words.get(at + 1)?.parse().ok()
}

#[cfg(test)]
#[path = "shots_tests.rs"]
mod tests;
