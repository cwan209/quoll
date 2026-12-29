//! The way to the network that the person's terminal has and the daemon may not. launchd starts the
//! daemon with what was set when it was installed: a company's proxy that the profile sets today is not
//! among it. On such a Mac Quoll's push could not resolve github.com, and the same push went through
//! from the terminal at once (Luke, 12/28). So when git or gh cannot get out, the login shell is asked.
//!
//! A proxy's address may hold a password: nothing from here is logged.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use captain_protocol::network_env::{NETWORK_ENV, network_env};

use crate::domains::proc::{self, Spec};

/// A profile that takes longer, or waits for an answer, must not hold up a push.
const WITHIN: Duration = Duration::from_secs(10);
/// How long an answer holds: a profile may look whether the VPN is on.
const HOLDS: Duration = Duration::from_secs(5 * 60);
/// Around the variables: a profile may print things of its own.
const FROM: &str = "captain-env-from";
const TO: &str = "captain-env-to";
/// What git, ssh and gh say, in lower case, when they did not get to the other side.
const NO_WAY_OUT: [&str; 14] = [
    "could not resolve host",
    "could not resolve proxy",
    "temporary failure in name resolution",
    "no such host",
    "failed to connect to",
    "couldn't connect to server",
    "error connecting to",
    "connection refused",
    "connection timed out",
    "dial tcp",
    "network is unreachable",
    "no route to host",
    // A firewall cuts the way without the proxy off.
    "ssl_connect: ssl_error_syscall",
    "recv failure: connection reset",
];

type Vars = BTreeMap<String, String>;
/// By shell and home, when each was asked.
type Said = BTreeMap<(String, String), (Instant, Vars)>;
static SAID: LazyLock<Mutex<Said>> = LazyLock::new(Mutex::default);

/// `env` with the network settings of the person's shell in place of its own, when `stderr` says that
/// there was no way out and that shell has others.
pub(super) async fn way_out(stderr: &str, env: &Vars) -> Option<Vars> {
    let said = stderr.to_lowercase();
    if !NO_WAY_OUT.iter().any(|w| said.contains(w)) {
        return None;
    }
    let theirs = network_env(&ask(env).await);
    let mut new = env.clone();
    new.retain(|k, _| !NETWORK_ENV.contains(&k.as_str()));
    if theirs.is_empty() || network_env(env) == theirs {
        return None;
    }
    new.extend(theirs);
    tracing::info!(
        "no way out to the network: trying again with the settings of the person's shell"
    );
    Some(new)
}

async fn ask(env: &Vars) -> Vars {
    let of = |k: &str| env.get(k).filter(|v| !v.is_empty()).cloned();
    // Without either there is no person's shell to ask.
    let (Some(shell), Some(home)) = (of("SHELL"), of("HOME")) else {
        return Vars::new();
    };
    let key = (shell, home);
    let known = SAID
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .filter(|(at, _)| at.elapsed() < HOLDS)
        .map(|(_, vars)| vars.clone());
    if let Some(vars) = known {
        return vars;
    }
    let mut own = env.clone();
    // An old value would look like the profile's.
    own.retain(|k, _| !NETWORK_ENV.contains(&k.as_str()) && !k.starts_with("GIT_"));
    own.insert("TERM".into(), "dumb".into());
    let out = proc::run(Spec {
        program: &key.0,
        // Interactive too: people set a proxy in either kind of file.
        args: vec![
            "-lic".into(),
            format!("echo {FROM}; /usr/bin/env; echo {TO}"),
        ],
        env: own,
        stdin: Some(""),
        timeout: WITHIN,
        linger: Some(Duration::ZERO),
        ..Spec::default()
    })
    .await;
    let vars = read(&out.stdout);
    SAID.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, (Instant::now(), vars.clone()));
    vars
}

fn read(said: &str) -> Vars {
    said.lines()
        .skip_while(|l| *l != FROM)
        .take_while(|l| *l != TO)
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| NETWORK_ENV.contains(k))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;
    use crate::domains::git::cmd::{GitOptions, git};

    /// The environment of a daemon whose person's shell runs `profile` first.
    fn daemon(dir: &std::path::Path, profile: &str) -> Vars {
        let shell = dir.join("shell");
        // Called with `-lic <command>`.
        let text = format!("#!/bin/sh\necho hello\n{profile}\neval \"$2\"\n");
        std::fs::write(&shell, text).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = proc::host_env();
        env.retain(|k, _| !NETWORK_ENV.contains(&k.as_str()));
        env.insert("SHELL".into(), shell.display().to_string());
        env.insert("HOME".into(), dir.display().to_string());
        env
    }

    #[tokio::test]
    async fn a_push_that_cannot_get_out_takes_the_proxy_of_the_persons_shell() {
        let dir = tempfile::tempdir().unwrap();
        let env = daemon(dir.path(), "export https_proxy=http://127.0.0.1:9");
        let to = |env: Vars| async move {
            let opts = GitOptions {
                env: Some(env),
                network: true,
                ..GitOptions::default()
            };
            let args = ["ls-remote", "https://no-such-host.invalid/a.git"];
            git(std::path::Path::new("/"), &args, &opts).await.stderr
        };
        let tried = to(env).await;
        assert!(tried.contains("127.0.0.1"), "{tried}");
        let none = tempfile::tempdir().unwrap();
        let tried = to(daemon(none.path(), "")).await;
        assert!(tried.contains("no-such-host.invalid"), "{tried}");
    }

    #[tokio::test]
    async fn the_shell_is_asked_only_when_there_is_no_way_out() {
        let dir = tempfile::tempdir().unwrap();
        let env = daemon(
            dir.path(),
            "touch \"$HOME/asked\"; export ALL_PROXY=http://p",
        );
        let refused = "! [rejected] main -> main (fetch first)";
        assert_eq!(way_out(refused, &env).await, None);
        assert!(!dir.path().join("asked").exists());
        let gone = "fatal: unable to access 'x': Could not resolve host: github.com";
        let new = way_out(gone, &env).await.unwrap();
        assert_eq!(new["ALL_PROXY"], "http://p");
        assert_eq!(new["NO_PROXY"], "127.0.0.1,localhost");
        assert_eq!(way_out(gone, &new).await, None, "it has them already");
    }
}
