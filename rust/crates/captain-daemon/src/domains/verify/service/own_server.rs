//! A check that starts a server and waits until its address answers (`start-server-and-test`,
//! `wait-on`, Playwright's `reuseExistingServer: true`) is as content with one that was there before:
//! with the person's dev server up, their code was tested and a task's broken work passed (exploratory
//! test with the real programs, 12/28). Nothing in the output shows it, so the port is looked at.
//!
//! Only a server that works in another checkout of the same repository counts. A database or another
//! project on the port is what the check asks for, or fails by itself.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use super::ports::{Server, servers, works_in};
use crate::domains::git::worktrees::Worktrees;

/// They wait for an address and go on, whoever answers.
const WAITS: [&str; 5] = [
    "start-server-and-test",
    "server-test",
    "start-test",
    "wait-on",
    "wait-port",
];

const RUNNERS: [&str; 6] = ["npm", "pnpm", "yarn", "bun", "npx", "bunx"];

/// Larger than any settings file.
const LARGEST: u64 = 256 * 1024;

static ADDRESS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]|tcp|\s):(\d{4,5})\b").ok()
});
static PORT_SETTING: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\bport:\s*(\d{4,5})\b").ok());

#[derive(Default, Deserialize)]
struct Package {
    #[serde(default)]
    scripts: std::collections::BTreeMap<String, String>,
}

fn small(at: &Path) -> Option<String> {
    let fits = at.metadata().is_ok_and(|m| m.len() <= LARGEST);
    fits.then(|| std::fs::read_to_string(at).ok()).flatten()
}

/// The words of a command, without what a shell takes away.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || "'\"`;&|()=".contains(c))
        .filter(|w| !w.is_empty())
}

/// `command` and every script of a `package.json` that it comes to.
fn all_it_runs(command: &str, cwd: &Path) -> Vec<String> {
    let mut texts = vec![command.to_owned()];
    if !words(command).any(|w| RUNNERS.contains(&w)) {
        return texts;
    }
    let folders = words(command).filter(|w| !w.starts_with(['/', '-']) && !w.contains(".."));
    let mut scripts: Vec<(String, String)> = [""]
        .into_iter()
        .chain(folders)
        .filter_map(|f| small(&cwd.join(f).join("package.json")))
        .filter_map(|t| serde_json::from_str::<Package>(&t).ok())
        .flat_map(|p| p.scripts)
        .collect();
    let mut n = 0;
    while let Some(text) = texts.get(n).cloned() {
        let named = |k: &str| words(&text).any(|w| w == k || w.strip_prefix("npm:") == Some(k));
        let (now, later) = scripts.into_iter().partition(|(k, _)| named(k));
        scripts = later;
        let now: Vec<(String, String)> = now;
        texts.extend(now.into_iter().map(|(_, script)| script));
        n += 1;
    }
    texts
}

fn found(regex: &LazyLock<Option<Regex>>, text: &str) -> Vec<u16> {
    let Some(regex) = regex.as_ref() else {
        return Vec::new();
    };
    let ports = regex.captures_iter(text).filter_map(|c| c.get(1));
    ports.filter_map(|p| p.as_str().parse().ok()).collect()
}

/// The ports where a server that these commands start would be taken for granted.
fn ports_waited_for(texts: &[String]) -> BTreeSet<u16> {
    let waits = |t: &&String| words(t).any(|w| WAITS.contains(&w));
    texts
        .iter()
        .filter(waits)
        .flat_map(|t| {
            // `start-server-and-test start 3000 test`
            let bare = words(t).filter_map(|w| w.parse::<u16>().ok().filter(|p| *p >= 1024));
            bare.chain(found(&ADDRESS, t)).collect::<Vec<_>>()
        })
        .collect()
}

/// Those in the settings of a Playwright that takes any server.
fn ports_of_settings(text: &str) -> Vec<u16> {
    if !text.contains("webServer") || !text.contains("reuseExistingServer: true") {
        return Vec::new();
    }
    let mut ports = found(&ADDRESS, text);
    ports.extend(found(&PORT_SETTING, text));
    ports
}

/// The server of another checkout that the check of `command` in `cwd` would take for its own.
pub(super) async fn stranger(w: &Worktrees, command: &str, cwd: &Path) -> Option<Server> {
    let texts = all_it_runs(command, cwd);
    let mut ports = ports_waited_for(&texts);
    if texts.iter().any(|t| t.contains("playwright")) {
        let files: Vec<PathBuf> = w.test_settings(cwd).await;
        let files = files.iter().filter_map(|f| small(f));
        ports.extend(files.flat_map(|t| ports_of_settings(&t)));
    }
    if ports.is_empty() {
        return None;
    }
    let own = w.common_dir(cwd).await?;
    for s in servers().await {
        if ports.contains(&s.port)
            && !works_in(&s, cwd)
            && s.dir.is_dir()
            && w.common_dir(&s.dir).await.as_ref() == Some(&own)
        {
            return Some(s);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_the_port_that_a_check_waits_for() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("web")).unwrap();
        let put = |at: &str, scripts: &str| {
            let text = format!(r#"{{"scripts": {{{scripts}}}}}"#);
            std::fs::write(d.path().join(at).join("package.json"), text).unwrap();
        };
        put(
            "",
            r#""dev": "vite --port 5173", "test": "vitest", "e2e": "start-server-and-test dev http://localhost:5173 cy",
               "cy": "cypress run", "short": "start-server-and-test dev 3000 cy", "colon": "server-test dev :3001 cy",
               "all": "run-s test e2e""#,
        );
        put("web", r#""ci": "wait-on tcp:4200 && jest""#);
        for (command, ports) in [
            ("npm run e2e", vec![5173]),
            ("pnpm all", vec![5173]),
            ("yarn short", vec![3000]),
            ("npm run colon", vec![3001]),
            ("cd web && npm run ci", vec![4200]),
            (
                "npx wait-on http://127.0.0.1:8080/health && ./it.sh",
                vec![8080],
            ),
            ("npm test", vec![]),
            ("npm run dev", vec![]),
            ("cargo test", vec![]),
            ("make e2e", vec![]),
        ] {
            let got = ports_waited_for(&all_it_runs(command, d.path()));
            assert_eq!(got.into_iter().collect::<Vec<_>>(), ports, "{command}");
        }
        let settings =
            |reuse: &str| format!("webServer: {{ port: 3000, reuseExistingServer: {reuse} }}");
        assert_eq!(ports_of_settings(&settings("true")), [3000]);
        assert!(ports_of_settings(&settings("!process.env.CI")).is_empty());
    }
}
