//! Which remote a repository's work goes to. It was always `origin`: a clone made with another name
//! (`git clone -o github`) counted as having no remote, and finished work landed on the local
//! default branch where the person expected a PR (exploratory MR43, 12/23).

use std::path::{Path, PathBuf};
use std::time::Duration;

use captain_protocol::{CaptainError, ErrorCode};

use super::Worktrees;
use super::pre_push::{Pushing, UNWANTED};
use super::restack::BY_PUSH;
use crate::domains::git::cmd::{GitOptions, git};
use crate::domains::proc::{self, Output, Spec};

const ORIGIN: &str = "origin";
const GITHUB: &str = "github.com";
const SSH_ANSWERS: Duration = Duration::from_secs(5);

/// What a push says when another one changed the branch while it ran.
const AT_ONCE: [&str; 2] = ["cannot lock ref", "reference already exists"];

/// Where a repository's work can go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remote {
    /// `origin`, the only one, or the one `remote.pushDefault` names.
    Is {
        name: String,
        only: bool,
    },
    /// Several, none of them called origin: the person's to say.
    Unclear(Vec<String>),
    Missing,
}

/// From `git config --get-regexp`: every remote with an address, and `remote.pushDefault`. Not `git
/// remote`: it also lists one that the person's own settings only configure (`remote.origin.prune`).
fn pick(config: &str) -> Remote {
    let mut names: Vec<&str> = Vec::new();
    let mut default = None;
    for (key, value) in config.lines().filter_map(|l| l.split_once(' ')) {
        let Some(key) = key.strip_prefix("remote.") else {
            continue;
        };
        if key == "pushdefault" {
            default = Some(value);
        } else if let Some((name, _)) = key.rsplit_once('.')
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    let only = names.len() == 1;
    let one = |name: &str| Remote::Is {
        name: name.to_owned(),
        only,
    };
    match names.as_slice() {
        [] => Remote::Missing,
        all if all.contains(&ORIGIN) => one(ORIGIN),
        [name] => one(name),
        all => default.filter(|d| all.contains(d)).map_or_else(
            || Remote::Unclear(all.iter().map(|&n| n.to_owned()).collect()),
            one,
        ),
    }
}

/// The remote that work goes to by these settings, as `git config --list` names them.
pub(super) fn remote_in(all: &[(String, String)]) -> Option<String> {
    let lines: Vec<String> = all
        .iter()
        .filter(|(k, _)| k == "remote.pushdefault" || k.ends_with("url"))
        .map(|(k, v)| format!("{k} {v}"))
        .collect();
    match pick(&lines.join("\n")) {
        Remote::Is { name, .. } => Some(name),
        _ => None,
    }
}

const KEYS: &str = r"^remote\.(pushdefault|.*\.(url|pushurl))$";

impl Worktrees {
    /// The same for a submodule's repository.
    pub(super) async fn remote_of_submodule(&self, sub: &Path) -> String {
        let opts = self.submodule_options(sub);
        let r = Box::pin(git(sub, &["config", "--get-regexp", KEYS], &opts)).await;
        match pick(&r.stdout) {
            Remote::Is { name, .. } => name,
            _ => ORIGIN.to_owned(),
        }
    }

    /// An error when git could not say: taken for "none", finished work would land on main where
    /// the person expects a PR.
    pub async fn remote(&self, repo: &Path) -> Result<Remote, CaptainError> {
        let r = self.raw(repo, &["config", "--get-regexp", KEYS]).await;
        // 1: no such key.
        if !matches!(r.code, 0 | 1) {
            let why = r.stderr.trim();
            return Err(CaptainError::new(
                ErrorCode::Internal,
                format!("could not read the remotes of {}: {why}", repo.display()),
            ));
        }
        Ok(pick(&r.stdout))
    }

    /// The remote's name for git; `origin` when there is none, which git then says.
    pub async fn remote_name(&self, repo: &Path) -> String {
        match self.remote(repo).await {
            Ok(Remote::Is { name, .. }) => name,
            _ => ORIGIN.to_owned(),
        }
    }

    /// The ref for the remote's copy of `branch`, as last seen.
    pub async fn remote_ref(&self, repo: &Path, branch: &str) -> String {
        format!("refs/remotes/{}/{branch}", self.remote_name(repo).await)
    }

    /// Pushes `branch`, never forced. A clone of one branch (`git clone --depth 1`) notes no other
    /// one it pushes, and what Quoll has sent is known by that note only: it could not tell that a
    /// version picked from an eval had gone out (exploratory test 12/25).
    pub async fn push(&self, repo: &Path, branch: &str) -> Output {
        self.push_while(repo, branch, &|| true).await
    }

    /// The same, unless nobody wants it any more once the repository's hook has run: that can take
    /// an hour. The output is then `UNWANTED`.
    pub async fn push_while(
        &self,
        repo: &Path,
        branch: &str,
        wanted: &(dyn Fn() -> bool + Send + Sync),
    ) -> Output {
        let opts = GitOptions {
            network: true,
            ..self.git_options(repo)
        };
        let (full, theirs) = (
            format!("refs/heads/{branch}"),
            self.remote_ref(repo, branch).await,
        );
        let at = async |r#ref: &str| {
            let r = self
                .raw(repo, &["rev-parse", "--verify", "--quiet", r#ref])
                .await;
            r.stdout.trim().to_owned()
        };
        let (tip, before) = (at(&full).await, at(&theirs).await);
        let remote = self.remote_name(repo).await;
        let going = Pushing {
            remote: &remote,
            url: &self.url_of(repo, &remote).await,
            from: &full,
            sha: &tip,
            branch,
            there: &before,
        };
        if let Some(refused) = self.hook_refuses(repo, branch, &going).await {
            return refused;
        }
        if !wanted() {
            return Output {
                code: 1,
                stdout: String::new(),
                stderr: UNWANTED.to_owned(),
                timed_out: false,
                left_running: false,
            };
        }
        // What the hook saw, not what was committed while it ran. A branch that is not there is
        // git's to name.
        let from = if tip.is_empty() { &full } else { &tip };
        let spec = format!("{from}:{full}");
        let mut out = Box::pin(git(repo, &["push", &remote, &spec], &opts)).await;
        // Quoll itself sent the same branch at that moment, for the PR stacked on it (random plan,
        // 12/27). Now git says that it is there, or why it cannot be.
        if out.code != 0 && AT_ONCE.iter().any(|said| out.stderr.contains(said)) {
            out = Box::pin(git(repo, &["push", &remote, &spec], &opts)).await;
        }
        if out.code == 0 && before != tip && at(&theirs).await == before {
            let args = [
                "update-ref",
                "--create-reflog",
                "-m",
                BY_PUSH,
                &theirs,
                &tip,
            ];
            let set = self.raw(repo, &args).await;
            if set.code != 0 {
                tracing::warn!(branch, why = set.stderr.trim(), "a push was not noted");
            }
        }
        out
    }

    /// Pushes the commit `sha` to `branch` on the remote, never forced: git refuses it when that has
    /// commits `sha` lacks. It is the work of the branch `own` here.
    pub async fn push_commit(&self, repo: &Path, own: &str, sha: &str, branch: &str) -> Output {
        let opts = GitOptions {
            network: true,
            ..self.git_options(repo)
        };
        let remote = self.remote_name(repo).await;
        let theirs = self.remote_ref(repo, branch).await;
        let there = ["rev-parse", "--verify", "--quiet", &theirs];
        let there = self.raw(repo, &there).await.stdout;
        let going = Pushing {
            remote: &remote,
            url: &self.url_of(repo, &remote).await,
            from: sha,
            sha,
            branch,
            there: there.trim(),
        };
        if let Some(refused) = self.hook_refuses(repo, own, &going).await {
            return refused;
        }
        let spec = format!("{sha}:refs/heads/{branch}");
        Box::pin(git(repo, &["push", &remote, &spec], &opts)).await
    }

    /// `gh`'s name of the repository (`GH_REPO`), where its own guess between several remotes could
    /// be another one than Captain pushes to: with a fork as `origin` it takes `upstream`, and looked
    /// there for a branch that only the fork has (exploratory test, 12/29).
    pub async fn gh_repo(&self, repo: &Path) -> Option<String> {
        let Ok(Remote::Is { name, only: false }) = self.remote(repo).await else {
            return None;
        };
        real_name(&self.url_of(repo, &name).await).await
    }

    /// The remote of `repo` that is `name` (`host/owner/name`), whatever it is called: a PR lies in
    /// `upstream` where `origin` is the person's fork.
    pub async fn remote_for(&self, repo: &Path, name: &str) -> Option<String> {
        let (_, wanted) = name.split_once('/')?;
        let r = self
            .raw(repo, &["config", "--get-regexp", r"^remote\..*\.url$"])
            .await;
        for (key, url) in r.stdout.lines().filter_map(|l| l.split_once(' ')) {
            let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
            let it = gh_name(url);
            // Asking ssh takes a moment: only for one that can be it.
            if it.is_some_and(|n| n.split_once('/').is_some_and(|(_, n)| same(n, wanted)))
                && real_name(url).await.is_some_and(|n| same(&n, name))
            {
                let remote = key.strip_prefix("remote.")?.strip_suffix(".url")?;
                return Some(remote.to_owned());
            }
        }
        None
    }

    /// The repository a linked worktree belongs to: the worktree can go, and what was made from it
    /// is then no longer git's to remove.
    pub async fn main_of(&self, dir: &Path) -> PathBuf {
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let r = self.raw(dir, &args).await;
        let git = PathBuf::from(r.stdout.trim());
        match git.parent() {
            Some(top) if r.code == 0 && git.ends_with(".git") => top.to_owned(),
            _ => dir.to_owned(),
        }
    }

    /// Where Captain pushes to; `None` without a remote.
    pub(super) async fn push_url(&self, repo: &Path) -> Option<String> {
        let Ok(Remote::Is { name, .. }) = self.remote(repo).await else {
            return None;
        };
        Some(self.url_of(repo, &name).await)
    }

    async fn url_of(&self, repo: &Path, name: &str) -> String {
        let url = ["remote", "get-url", "--push", name];
        self.raw(repo, &url).await.stdout.trim().to_owned()
    }
}

/// [`gh_name`] with the host that ssh really goes to: with two accounts, `~/.ssh/config` has a host
/// `github-work` of the person's own making. `gh` knows no such host, and what holds for GitHub did
/// not count there (12/28).
pub(super) async fn real_name(url: &str) -> Option<String> {
    let name = gh_name(url)?;
    let (host, path) = name.split_once('/')?;
    let by_ssh = url.starts_with("ssh://") || !url.contains("://");
    if !by_ssh || host.eq_ignore_ascii_case(GITHUB) || host.starts_with('-') {
        return Some(name);
    }
    // Reads the settings only, and connects to nothing.
    let asked = proc::run(Spec {
        program: "ssh",
        args: vec!["-G".into(), host.into()],
        env: proc::host_env(),
        timeout: SSH_ANSWERS,
        ..Spec::default()
    });
    let real = hostname(&asked.await.stdout).unwrap_or_else(|| host.to_owned());
    Some(format!("{real}/{path}"))
}

/// From what `ssh -G` prints. GitHub answers ssh on port 443 under another name.
fn hostname(settings: &str) -> Option<String> {
    let host = settings
        .lines()
        .find_map(|l| l.strip_prefix("hostname "))?
        .trim()
        .to_ascii_lowercase();
    let github = host == GITHUB || host == "ssh.github.com";
    Some(if github { GITHUB.to_owned() } else { host })
}

/// `[host/]owner/name` of a remote's address.
fn gh_name(url: &str) -> Option<String> {
    let at = match url.split_once("://") {
        Some((_, rest)) => rest.to_owned(),
        // `git@github.com:owner/name.git`
        None => url.replacen(':', "/", 1),
    };
    let at = at.rsplit_once('@').map_or(at.as_str(), |(_, a)| a);
    let at = at.trim_end_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = at.split('/').collect();
    let [host, owner, name] = parts.as_slice() else {
        return None;
    };
    let host = host.split(':').next().unwrap_or(host);
    (!host.is_empty() && !owner.is_empty() && !name.is_empty())
        .then(|| format!("{host}/{owner}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(name: &str, only: bool) -> Remote {
        Remote::Is {
            name: name.into(),
            only,
        }
    }

    #[test]
    fn the_only_one_whatever_its_name_and_origin_before_others() {
        assert_eq!(pick(""), Remote::Missing);
        assert_eq!(
            pick("remote.github.url git@github.com:a/b.git\n"),
            is("github", true)
        );
        assert_eq!(
            pick("remote.my.fork.url u\nremote.my.fork.pushurl v"),
            is("my.fork", true)
        );
        let two = "remote.mine.url u\nremote.theirs.url v\n";
        assert_eq!(
            pick(two),
            Remote::Unclear(vec!["mine".into(), "theirs".into()])
        );
        assert_eq!(
            pick(&format!("{two}remote.origin.url w")),
            is("origin", false)
        );
        assert_eq!(
            pick(&format!("{two}remote.pushdefault theirs")),
            is("theirs", false)
        );
        let elsewhere = format!("{two}remote.pushdefault elsewhere");
        assert!(matches!(pick(&elsewhere), Remote::Unclear(_)));
    }

    #[test]
    fn a_remotes_address_gives_ghs_name() {
        for url in [
            "git@github.com:acme/app.git",
            "https://github.com/acme/app",
            "https://me@github.com/acme/app.git/",
            "ssh://git@github.com:22/acme/app.git",
        ] {
            assert_eq!(
                gh_name(url).as_deref(),
                Some("github.com/acme/app"),
                "{url}"
            );
        }
        assert_eq!(gh_name("/srv/git/app.git"), None);
    }

    #[test]
    fn a_host_of_the_persons_own_making_is_the_one_behind_it() {
        let real = |name: &str| hostname(&format!("user git\nhostname {name}\nport 22\n"));
        assert_eq!(real("github.com").as_deref(), Some("github.com"));
        assert_eq!(real("ssh.github.com").as_deref(), Some("github.com"));
        assert_eq!(real("Git.Example.com").as_deref(), Some("git.example.com"));
        assert_eq!(hostname(""), None);
    }
}
