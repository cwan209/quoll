//! A check that starts a server on a fixed port meets whoever has that port: the person's own dev
//! server, another task's. Playwright's usual settings take one that answers for the check's own
//! (`reuseExistingServer: !process.env.CI`), so broken work passed on somebody else's code
//! (exploratory test, 12/27). With `CI` set it refuses instead, as it does on GitHub. That is set
//! only where it decides this: it makes some package managers and builds stricter.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Verify;
use super::came_back::NOT_OURS;
use crate::domains::lsof::lsof;

/// Larger than any settings file.
const LARGEST: u64 = 256 * 1024;

/// A program that waits for connections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Server {
    pid: u32,
    program: String,
    pub(super) port: u16,
    /// Where it works; empty when that cannot be read.
    pub(super) dir: PathBuf,
}

/// The output says that a port was not free.
pub(super) fn port_taken(output: &str) -> bool {
    let text = output.to_ascii_lowercase();
    ["eaddrinuse", "address already in use", "is already used"]
        .iter()
        .any(|s| text.contains(s))
}

/// `lsof -F`: a letter and its value on each line, `p` begins a process.
fn processes(listed: &str) -> impl Iterator<Item = (u32, Vec<(char, &str)>)> {
    let mut all: Vec<(u32, Vec<(char, &str)>)> = Vec::new();
    for line in listed.lines() {
        let mut chars = line.chars();
        let (Some(what), value) = (chars.next(), chars.as_str()) else {
            continue;
        };
        if what == 'p' {
            all.push((value.parse().unwrap_or_default(), Vec::new()));
        } else if let Some((_, fields)) = all.last_mut() {
            fields.push((what, value));
        }
    }
    all.into_iter()
}

/// Of this user's programs. None where there is no `lsof`.
pub(super) async fn servers() -> Vec<Server> {
    let listed = lsof(&["-iTCP", "-sTCP:LISTEN", "-Fpcn"]).await;
    let mut found = Vec::new();
    for (pid, fields) in processes(&listed) {
        let named = |c| fields.iter().find(|f| f.0 == c).map(|f| f.1.to_owned());
        let addresses = fields.iter().filter(|f| f.0 == 'n');
        let mut ports: Vec<u16> = addresses
            .filter_map(|f| f.1.rsplit(':').next()?.parse().ok())
            .collect();
        ports.sort_unstable();
        ports.dedup();
        found.extend(ports.into_iter().map(|port| Server {
            pid,
            program: named('c').unwrap_or_default(),
            port,
            dir: PathBuf::new(),
        }));
    }
    if found.is_empty() {
        return found;
    }
    let pids: Vec<String> = found.iter().map(|s| s.pid.to_string()).collect();
    let dirs = lsof(&["-a", "-p", &pids.join(","), "-d", "cwd", "-Fpn"]).await;
    let dirs: BTreeMap<u32, PathBuf> = processes(&dirs)
        .filter_map(|(pid, f)| Some((pid, f.iter().find(|f| f.0 == 'n')?.1.into())))
        .collect();
    for s in &mut found {
        s.dir = dirs.get(&s.pid).cloned().unwrap_or_default();
    }
    found
}

pub(super) fn works_in(s: &Server, dir: &Path) -> bool {
    let real = dir.canonicalize();
    s.dir.starts_with(dir) || real.is_ok_and(|r| s.dir.starts_with(r))
}

/// Who had the port that `output` complains of, for the agent whose check in `own` failed.
fn holder(output: &str, servers: &[Server], own: &Path) -> Option<String> {
    let numbers = |port: u16| {
        let mut words = output.split(|c: char| !c.is_ascii_digit());
        words.any(|w| w.parse() == Ok(port))
    };
    let there = || servers.iter().filter(|s| numbers(s.port));
    // A program that starts another has a copy of itself for a moment, which holds the port too. It
    // was gone when `lsof` was asked where it works, and named instead of the real one (12/30).
    let s = there()
        .find(|s| !s.dir.as_os_str().is_empty())
        .or_else(|| there().next())?;
    let (port, program, pid, dir) = (s.port, &s.program, s.pid, s.dir.display());
    let held = format!("Port {port} is held by `{program}` (pid {pid}), started in {dir}.");
    Some(if works_in(s, own) {
        format!("{held} That is this task's own worktree: stop it before you hand over.")
    } else {
        format!(
            "{held} {NOT_OURS}, so the work may be right: change neither it nor the tests' settings for this, and do not stop that program. If the port is still held, ask the person to free it; Quoll then checks again by itself."
        )
    })
}

impl Verify {
    /// Playwright is to start a server of its own for the check in `cwd`. Not when the worker left
    /// one running there, which serves the same code.
    pub(super) async fn needs_own_server(&self, cwd: &Path) -> bool {
        let mut reuses = false;
        for f in self.worktrees.test_settings(cwd).await {
            let small = f.metadata().is_ok_and(|m| m.len() <= LARGEST);
            let text = small.then(|| std::fs::read_to_string(&f).unwrap_or_default());
            reuses |= text
                .is_some_and(|t| t.contains("reuseExistingServer") && t.contains("process.env.CI"));
        }
        reuses && !servers().await.iter().any(|s| works_in(s, cwd))
    }
}

/// See [`holder`].
pub(super) async fn port_holder(output: &str, own: &Path) -> Option<String> {
    if !port_taken(output) {
        return None;
    }
    holder(output, &servers().await, own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_is_gone_again_is_not_named() {
        let on = |pid, dir: &str| Server {
            pid,
            program: "node".into(),
            port: 4173,
            dir: dir.into(),
        };
        let said = "EADDRINUSE: address already in use :::4173";
        let who = |servers: &[Server]| holder(said, servers, Path::new("/w/t1")).unwrap();
        let both = who(&[on(8, ""), on(7, "/w/t1")]);
        assert!(both.contains("(pid 7)") && both.contains("own worktree"));
        assert!(who(&[on(8, "")]).contains("(pid 8)"));
    }

    #[tokio::test]
    async fn it_says_who_has_the_port() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let here = std::env::current_dir().unwrap();
        let said = format!("Error: http://localhost:{port} is already used, make sure");
        if servers().await.is_empty() {
            return; // no `lsof` on this machine
        }
        let own = port_holder(&said, &here).await.unwrap();
        assert!(
            own.contains(&format!("(pid {})", std::process::id())),
            "{own}"
        );
        assert!(own.contains("own worktree"), "{own}");
        let other = port_holder(&said, Path::new("/elsewhere")).await.unwrap();
        assert!(other.contains("not this task's"), "{other}");
        assert_eq!(port_holder(&format!("{port} failed"), &here).await, None);
        let free = "listen EADDRINUSE: address already in use :::1";
        assert_eq!(port_holder(free, &here).await, None);
    }
}
