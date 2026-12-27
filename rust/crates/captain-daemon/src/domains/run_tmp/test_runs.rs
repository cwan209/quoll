//! What test runs leave in an agent's temporary directory. pytest keeps the files of its last three
//! runs: of a suite that writes 4 GB of samples that was over 20 GB in 100 minutes with five agents,
//! and it stayed for a week after them (Luke's Mac, 12/27).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::set_aside;

/// A run that was killed leaves its lock, and pytest respects that for three days.
const LOCK_IS_OLD: Duration = Duration::from_secs(60 * 60);

fn dirs(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    // Of the entry itself, so no link is followed.
    all.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

fn name(dir: &Path) -> &str {
    dir.file_name().and_then(|n| n.to_str()).unwrap_or_default()
}

const PYTEST: &str = "pytest-of-";
/// Node's own cache, which it makes again: 2.3 GB in 452 directories of runs (12/27).
const NODE: &str = "node-compile-cache";

/// What a tool named so in `dir`, or in what Claude makes of it for commands (`of_commands`).
fn made_by(tool: &str, dir: &Path) -> Vec<PathBuf> {
    let below = dirs(dir).filter(|d| name(d).starts_with("claude-"));
    std::iter::once(dir.to_owned())
        .chain(below)
        .flat_map(|d| dirs(&d).collect::<Vec<_>>())
        .filter(|d| name(d).starts_with(tool))
        .collect()
}

fn runs(dir: &Path) -> bool {
    let lock = fs::symlink_metadata(dir.join(".lock")).and_then(|m| m.modified());
    lock.is_ok_and(|at| {
        SystemTime::now()
            .duration_since(at)
            .is_ok_and(|age| age < LOCK_IS_OLD)
    })
}

/// Puts all of it aside, and Node's cache: its agent is gone.
pub(super) fn all(dir: &Path, going: &Path) {
    for of in [PYTEST, NODE].iter().flat_map(|tool| made_by(tool, dir)) {
        set_aside(&of, going);
    }
}

/// Puts what is older than the newest run aside, as pytest does itself two runs later.
pub(super) fn older(dir: &Path, going: &Path) {
    for of in made_by(PYTEST, dir) {
        let mut found: Vec<(u64, PathBuf)> = dirs(&of)
            .filter_map(|d| Some((name(&d).strip_prefix("pytest-")?.parse().ok()?, d)))
            .collect();
        found.sort();
        found.pop();
        for (_, run) in found.iter().filter(|(_, d)| !runs(d)) {
            set_aside(run, going);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_test_run_and_those_still_going_stay_while_the_agent_works() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, going) = (tmp.path().join("a"), tmp.path().join("going"));
        let of = dir.join("claude-501/pytest-of-luke");
        let old = SystemTime::now() - 2 * LOCK_IS_OLD;
        for n in [8, 9, 10, 11, 12] {
            fs::create_dir_all(of.join(format!("pytest-{n}/test_a0"))).unwrap();
        }
        fs::File::create(of.join("pytest-10/.lock")).unwrap();
        let killed = fs::File::create(of.join("pytest-9/.lock")).unwrap();
        killed.set_modified(old).unwrap();
        std::os::unix::fs::symlink(of.join("pytest-12"), of.join("pytest-current")).unwrap();
        let own = dir.join("claude-501/clone/pytest-of-luke/pytest-1");
        let cache = dir.join("node-compile-cache");
        for d in [&own, &cache] {
            fs::create_dir_all(d).unwrap();
        }

        older(&dir, &going);
        let mut left: Vec<String> = dirs(&of).map(|d| name(&d).to_owned()).collect();
        left.sort();
        assert_eq!(left, ["pytest-10", "pytest-12"]);
        assert_eq!(dirs(&going).count(), 3);
        assert!(cache.exists());

        all(&dir, &going);
        assert!(!of.exists() && !cache.exists() && own.exists());
    }
}
