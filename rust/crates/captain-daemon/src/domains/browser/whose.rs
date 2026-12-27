//! Whose page a localhost address is. Two tasks of one repository want the same port, or the person's
//! own server has it: whoever comes second gets the other one's page, which looks just like its own.
//! A verifier was shown it without a word, and would judge other work (tried 12/27).
//!
//! Only a verifier is refused: it judges what is in its own directory. A worker may have been asked to
//! look at what the person runs. A server that is neither in another worktree nor in the person's
//! checkout is let through, and so is one nobody can tell anything about (`lsof` shows no other user's).

use std::path::{Path, PathBuf};
use std::time::Duration;

use captain_protocol::{CaptainError, ErrorCode, Role};
use url::Url;

use super::{Browser, err, guards};
use crate::domain::Call;
use crate::domains::proc::{self, Spec};

const LSOF_MS: Duration = Duration::from_secs(5);

/// What `lsof -F` printed behind `tag`, one a line.
fn fields(out: &str, tag: char) -> Vec<&str> {
    out.lines().filter_map(|l| l.strip_prefix(tag)).collect()
}

async fn lsof(args: &[&str]) -> String {
    // It says 1 too when it could not look at one of several.
    proc::run(Spec {
        program: "lsof",
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        env: proc::host_env(),
        timeout: LSOF_MS,
        ..Spec::default()
    })
    .await
    .stdout
}

/// The directories of the programs that listen on `port`.
async fn dirs_at(port: u16) -> Vec<PathBuf> {
    let at = format!("-iTCP:{port}");
    let who = lsof(&["-nP", &at, "-sTCP:LISTEN", "-Fp"]).await;
    let pids = fields(&who, 'p').join(",");
    if pids.is_empty() {
        return Vec::new();
    }
    let dirs = lsof(&["-a", "-d", "cwd", "-Fn", "-p", &pids]).await;
    fields(&dirs, 'n').into_iter().map(PathBuf::from).collect()
}

/// The directory of other work that the page comes from, when none of `at` is in `own`.
fn of_others<'a>(at: &'a [PathBuf], own: &Path, others: &[PathBuf]) -> Option<&'a PathBuf> {
    if at.iter().any(|d| d.starts_with(own)) {
        return None;
    }
    at.iter().find(|d| others.iter().any(|o| d.starts_with(o)))
}

fn real(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl Browser {
    /// Refuses a verifier the page at `url` when the server there was started for other work.
    pub(super) async fn is_own_page(&self, call: &Call, url: &str) -> Result<(), CaptainError> {
        let run = call.caller.run.as_ref();
        let Some(run) = run.filter(|r| r.role == Role::Verifier && guards::is_local(url)) else {
            return Ok(());
        };
        let Some(port) = Url::parse(url).ok().and_then(|u| u.port_or_known_default()) else {
            return Ok(());
        };
        let own = real(self.store.query(|c| c.run_get(&run.id))?.run.cwd);
        let tree = match &run.task_id {
            Some(task) => self.store.query(|c| c.worktree_for_task(task))?,
            None => None,
        };
        let mut others = vec![real(&self.opts.worktrees_dir)];
        others.extend(tree.map(|t| real(t.repo)));
        let at = dirs_at(port).await;
        let Some(dir) = of_others(&at, &own, &others) else {
            return Ok(());
        };
        Err(err(
            ErrorCode::Conflict,
            format!(
                "port {port} shows other work: the server there was started in {}, and you judge what is in {}",
                dir.display(),
                own.display()
            ),
        )
        .with_hint("leave that server alone, start this work's own on another, free port, and look there; read what it printed, since some take the next port or stop when theirs is taken"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_of_other_work_is_refused() {
        let own = Path::new("/h/worktrees/a");
        let others = ["/h/worktrees", "/code/shop"].map(PathBuf::from);
        let whose = |at: &[&str]| {
            let at: Vec<PathBuf> = at.iter().map(PathBuf::from).collect();
            of_others(&at, own, &others).cloned()
        };
        assert_eq!(
            whose(&["/h/worktrees/b/web"]),
            Some("/h/worktrees/b/web".into())
        );
        assert_eq!(whose(&["/code/shop"]), Some("/code/shop".into()));
        // Its name only starts the same.
        assert!(whose(&["/h/worktrees/ab"]).is_some());
        for fine in [
            &["/h/worktrees/a/web"][..],
            &["/"],
            &["/code/shop2"],
            &[],
            // One on each of the two addresses of localhost: nobody can tell which one answers.
            &["/code/shop", "/h/worktrees/a"],
        ] {
            assert_eq!(whose(fine), None, "{fine:?}");
        }
    }

    #[tokio::test]
    async fn it_finds_where_a_server_was_started() {
        let here = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = here.local_addr().unwrap().port();
        let dir = real(std::env::current_dir().unwrap());
        assert_eq!(dirs_at(port).await, [dir]);
        drop(here);
        assert!(dirs_at(port).await.is_empty());
    }
}
