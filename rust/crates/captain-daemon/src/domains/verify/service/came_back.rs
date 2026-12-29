//! A check that failed because something on this machine was not there: the database was not started,
//! Docker was not running, the person's own server had the port. Once they saw to it, nothing went
//! on: the card still asked them to start the check, one for each task (exploratory test, 12/28).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use captain_core::{AskKind, AskListParams, AskState, Run, RunState};
use nix::errno::Errno;
use nix::sys::signal::kill;
use nix::unistd::Pid;
use regex::Regex;
use tokio::net::{TcpStream, UnixStream};

use super::Verify;

/// In a hint, before what is waited for.
const NOBODY: &str = "Nothing answers at ";
pub(super) const NOT_OURS: &str = "That is not this task's";
const WITHIN: Duration = Duration::from_secs(1);

/// What a check could not do without.
#[derive(Debug, PartialEq, Eq)]
enum Lack {
    Service(u16),
    Socket(PathBuf),
    /// A program that has the port.
    Gone(i32),
}

/// `127.0.0.1:5432`, `"localhost" (127.0.0.1), port 5432`: a port of this machine.
static HERE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"(?:localhost|127\.0\.0\.1|::1)["'`\])]*(?::|,? port )(\d{2,5})\b"#).ok()
});
static SOCKET: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"unix://(/[^\s'`]+\.sock)\b").ok());
static HOLDER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\(pid (\d+)\)").ok());

fn first<'a>(re: &LazyLock<Option<Regex>>, text: &'a str) -> Option<&'a str> {
    Some(re.as_ref()?.captures(text)?.get(1)?.as_str())
}

fn refused(output: &str) -> Option<Lack> {
    output.lines().find_map(|line| {
        let low = line.to_ascii_lowercase();
        if low.contains("cannot connect to the docker daemon") {
            return Some(Lack::Socket(first(&SOCKET, line)?.into()));
        }
        let says = ["refused", "can't reach database"]
            .iter()
            .any(|s| low.contains(s));
        let port = says.then(|| first(&HERE, line)?.parse().ok()).flatten()?;
        Some(Lack::Service(port))
    })
}

/// What the check needs and does not find, if `output` says so and it is still not there.
pub(super) async fn not_running(output: &str) -> Option<String> {
    let lack = refused(output)?;
    if lack.is_over().await {
        return None;
    }
    let at = match &lack {
        Lack::Service(port) => format!("port {port}"),
        Lack::Socket(path) => format!("`{}`", path.display()),
        Lack::Gone(_) => return None,
    };
    Some(format!(
        "{NOBODY}{at} of this machine. If the checks need a database or another service there, the work may be right and the person has to start it; Quoll then checks again by itself."
    ))
}

impl Lack {
    /// From the body of a card, as [`not_running`] and `ports.rs` write it.
    fn of(body: &str) -> Option<Self> {
        if let Some((_, rest)) = body.rsplit_once(NOBODY) {
            if let Some(path) = rest.strip_prefix('`') {
                return Some(Self::Socket(path.split('`').next()?.into()));
            }
            let port = rest.strip_prefix("port ")?.split(' ').next()?;
            return Some(Self::Service(port.parse().ok()?));
        }
        let (held, _) = body.rsplit_once(NOT_OURS)?;
        let held = held.lines().last()?;
        Some(Self::Gone(first(&HOLDER, held)?.parse().ok()?))
    }

    async fn is_over(&self) -> bool {
        let answers = async {
            match self {
                Self::Service(port) => TcpStream::connect(("localhost", *port)).await.is_ok(),
                Self::Socket(path) => UnixStream::connect(Path::new(path)).await.is_ok(),
                Self::Gone(pid) => kill(Pid::from_raw(*pid), None) == Err(Errno::ESRCH),
            }
        };
        tokio::time::timeout(WITHIN, answers).await.unwrap_or(false)
    }
}

impl Verify {
    /// Checks again what lacked something that is there now. `lacked` holds the cards for which it
    /// was seen missing: one that fails though the service answers must not be checked for ever.
    pub(super) async fn check_what_came_back(self: &Arc<Self>, lacked: &mut HashSet<String>) {
        let p = AskListParams {
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = self.store.query(|c| c.ask_all(&p)).unwrap_or_default();
        lacked.retain(|id| open.iter().any(|a| a.id == *id));
        for a in open.iter().filter(|a| a.kind == AskKind::VerifyFail) {
            let (Some(task), Some(lack)) = (a.task_id.as_deref(), Lack::of(&a.body)) else {
                continue;
            };
            if !lack.is_over().await {
                lacked.insert(a.id.clone());
                continue;
            }
            // Its worker is on it, and hands it over for a check of its own.
            let busy = |w: Option<Run>| w.is_some_and(|w| w.state == RunState::Working);
            if self.worker_of(task).map_or(true, busy) || !lacked.remove(&a.id) {
                continue;
            }
            if let Err(e) = self.verify_or_tell(task, "what it lacked is there").await {
                tracing::warn!(task, error = %e, "the check still cannot run");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_there_is_read_from_the_output() {
        for says in [
            "Error: connect ECONNREFUSED 127.0.0.1:5432",
            "connect ECONNREFUSED ::1:5432",
            r#"connection to server at "localhost" (127.0.0.1), port 5432 failed: Connection refused"#,
            "dial tcp 127.0.0.1:5432: connect: connection refused",
            "dial tcp [::1]:5432: connect: connection refused",
            "Error 111 connecting to localhost:5432. Connection refused.",
            "ok\nCan't reach database server at `localhost:5432`",
        ] {
            assert_eq!(refused(says), Some(Lack::Service(5432)), "{says}");
        }
        let docker = "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?";
        let socket = Lack::Socket("/var/run/docker.sock".into());
        assert_eq!(refused(docker), Some(socket));
        for other in [
            "connect ECONNREFUSED 10.0.0.7:5432",
            "GET http://localhost:3000/a 200",
            "the offer was refused",
        ] {
            assert_eq!(refused(other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn a_card_tells_what_it_waits_for() {
        let refusing = |port| format!("connect ECONNREFUSED 127.0.0.1:{port}");
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let output = refusing(there.local_addr().unwrap().port());
        assert_eq!(not_running(&output).await, None, "it answers by now");
        // Bound and not listening: it refuses, and no other test can take the port.
        let silent = tokio::net::TcpSocket::new_v4().unwrap();
        silent.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let port = silent.local_addr().unwrap().port();
        let output = refusing(port);
        let hint = not_running(&output).await.unwrap();
        let card = format!("Verification of \"A\" fail:\n{output}\n\n{hint}");
        assert_eq!(Lack::of(&card), Some(Lack::Service(port)));
        let at = "Nothing answers at `/run/d.sock` of this machine.";
        assert_eq!(Lack::of(at), Some(Lack::Socket("/run/d.sock".into())));
        let mine = i32::try_from(std::process::id()).unwrap();
        let taken = format!(
            "(pid 1)\n\nPort 3000 is held by `node` (pid {mine}), started in /a. {NOT_OURS}, so"
        );
        let lack = Lack::of(&taken).unwrap();
        assert_eq!(lack, Lack::Gone(mine));
        assert!(!lack.is_over().await);
        assert_eq!(Lack::of("(pid 3) 2 tests failed"), None);
    }
}
