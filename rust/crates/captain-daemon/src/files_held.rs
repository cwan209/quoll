//! Which programs hold the computer's open files, kept for when there are none left: a push, an
//! agent's hook and Docker all failed, and nobody could tell what had used them up (Luke, 12/29).
//! `<logs>/open-files.json` holds the last count. It stays on this computer, and has numbers and
//! names of programs only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use captain_mux::open_files::{self, Process};
use serde::Serialize;

use crate::own_lock;
use crate::runtime::Runtime;

const FILE: &str = "open-files.json";
/// The whole computer's number is one cheap question.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// One count tells for this long.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// What fills up may do so between two looks, and a program that then crashes is gone.
const NEARLY_FULL_PERCENT: u64 = 80;
const TOP: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: String,
    pub files: u64,
    pub processes: u64,
    /// Of `files`, those of Quoll and of what it started.
    pub files_from_quoll: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub at: String,
    pub why: String,
    pub open: Option<u64>,
    pub limit: Option<u64>,
    /// Of the daemon, and so of each agent that sets no other.
    pub limit_of_one_process: Option<u64>,
    pub daemon: u64,
    /// By everything that the daemon started.
    pub started_by_daemon: u64,
    pub processes: usize,
    /// Those of other users, whose files the system does not show.
    pub not_shown: usize,
    pub programs: Vec<Program>,
}

#[derive(Debug, Default)]
struct State {
    last: Option<Instant>,
    /// The programs of the last count, for a card.
    most: Option<String>,
    /// Counted while no file could be opened to keep it in.
    unsaved: Option<Count>,
}

#[derive(Debug, Default)]
pub struct FilesHeld(Mutex<State>);

fn from_daemon(all: &[Process], daemon: i32) -> Vec<i32> {
    let mut below: HashMap<i32, Vec<i32>> = HashMap::new();
    for p in all.iter().filter(|p| p.pid != p.parent) {
        below.entry(p.parent).or_default().push(p.pid);
    }
    let mut found = vec![daemon];
    let mut next = 0;
    while let Some(pid) = found.get(next) {
        next += 1;
        found.extend(below.remove(pid).unwrap_or_default());
    }
    found
}

fn tally(all: &[Process], daemon: i32) -> Count {
    let ours = from_daemon(all, daemon);
    let mut programs: HashMap<&str, Program> = HashMap::new();
    let (mut own, mut started) = (0, 0);
    for p in all {
        let Some(files) = p.files else { continue };
        let sum = programs.entry(&p.name).or_default();
        sum.files += files;
        sum.processes += 1;
        if p.pid == daemon {
            own = files;
        } else if ours.contains(&p.pid) {
            started += files;
        } else {
            continue;
        }
        sum.files_from_quoll += files;
    }
    let mut programs: Vec<Program> = programs
        .into_iter()
        .map(|(name, p)| Program {
            name: name.to_owned(),
            ..p
        })
        .collect();
    programs.sort_by(|a, b| b.files.cmp(&a.files).then_with(|| a.name.cmp(&b.name)));
    programs.truncate(TOP);
    Count {
        at: String::new(),
        why: String::new(),
        open: None,
        limit: None,
        limit_of_one_process: None,
        daemon: own,
        started_by_daemon: started,
        processes: all.len(),
        not_shown: all.iter().filter(|p| p.files.is_none()).count(),
        programs,
    }
}

/// How many a card names.
const NAMED: usize = 3;

fn most(programs: &[Program]) -> Option<String> {
    let named = programs.iter().take(NAMED).filter(|p| p.files > 0);
    let named: Vec<String> = named
        .map(|p| format!("{} {}", p.name.replace(char::is_control, " "), p.files))
        .collect();
    (!named.is_empty()).then(|| named.join(", "))
}

fn nearly_full((open, limit): (u64, u64)) -> bool {
    open.saturating_mul(100) >= limit.saturating_mul(NEARLY_FULL_PERCENT)
}

impl Runtime {
    fn files_file(&self) -> PathBuf {
        self.config.logs_dir.join(FILE)
    }

    /// Something failed for want of an open file or a process, or nearly will: `why`, in words that
    /// name no work. Counts at once, before what holds them lets go.
    pub fn count_files(self: &Arc<Self>, why: &'static str) {
        {
            let mut held = own_lock::lock(&self.files_held.0);
            if held.last.is_some_and(|t| t.elapsed() < FRESH) {
                return;
            }
            held.last = Some(Instant::now());
        }
        let rt = Arc::clone(self);
        std::mem::drop(tokio::task::spawn_blocking(move || {
            let daemon = i32::try_from(std::process::id()).unwrap_or(0);
            let whole = open_files::in_system();
            let count = Count {
                at: rt.clock.now_iso(),
                why: why.to_owned(),
                open: whole.map(|w| w.0),
                limit: whole.map(|w| w.1),
                limit_of_one_process: crate::open_files::limit(),
                ..tally(&open_files::processes(), daemon)
            };
            tracing::warn!(
                why,
                open = count.open,
                limit = count.limit,
                daemon = count.daemon,
                started_by_daemon = count.started_by_daemon,
                most = ?count.programs.first(),
                "counted the open files"
            );
            {
                let mut held = own_lock::lock(&rt.files_held.0);
                held.most = most(&count.programs);
                held.unsaved = Some(count);
            }
            rt.save_files();
        }));
    }

    /// The programs that held the most when it was counted last: `docker 9000, node 500`.
    #[must_use]
    pub fn most_files(&self) -> Option<String> {
        own_lock::lock(&self.files_held.0).most.clone()
    }

    fn save_files(&self) {
        let Some(count) = own_lock::lock(&self.files_held.0).unsaved.take() else {
            return;
        };
        let text = serde_json::to_string_pretty(&count).unwrap_or_default();
        if let Err(e) = std::fs::write(self.files_file(), text) {
            tracing::warn!(error = %e, "the count of open files is kept for later");
            // A newer one goes first.
            own_lock::lock(&self.files_held.0)
                .unsaved
                .get_or_insert(count);
        }
    }

    /// Looks now and then for as long as the daemon runs.
    pub fn watch_files(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = rt.shutdown.cancelled() => return,
                    () = tokio::time::sleep(LOOK_EVERY) => {}
                }
                if open_files::in_system().is_some_and(nearly_full) {
                    rt.count_files("nearly full");
                }
                rt.save_files();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: i32, parent: i32, name: &str, files: Option<u64>) -> Process {
        Process {
            pid,
            parent,
            name: name.to_owned(),
            files,
        }
    }

    #[test]
    fn programs_are_summed_and_quolls_share_is_told() {
        let all = [
            process(1, 0, "launchd", None),
            process(10, 1, "capi", Some(20)),
            process(11, 10, "claude", Some(30)),
            process(12, 11, "node", Some(400)),
            process(20, 1, "node", Some(100)),
            process(30, 1, "docker", Some(9000)),
        ];
        let c = tally(&all, 10);
        assert_eq!((c.daemon, c.started_by_daemon), (20, 430));
        assert_eq!((c.processes, c.not_shown), (6, 1));
        let names: Vec<&str> = c.programs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["docker", "node", "claude", "capi"]);
        let on_card = most(&c.programs).unwrap();
        assert_eq!(on_card, "docker 9000, node 500, claude 30");
        assert_eq!(most(&[]), None);
        let node = &c.programs[1];
        assert_eq!(
            (node.files, node.processes, node.files_from_quoll),
            (500, 2, 400)
        );
    }

    #[test]
    fn nearly_full_is_four_fifths() {
        assert!(!nearly_full((79, 100)));
        assert!(nearly_full((80, 100)));
        assert!(nearly_full((u64::MAX, u64::MAX)));
    }
}
