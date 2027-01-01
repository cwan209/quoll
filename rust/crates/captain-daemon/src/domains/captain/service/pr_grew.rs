//! What GitHub knows of a PR beside its page: anything of its repository, and when a commit was pushed.

use captain_protocol::CaptainError;

use super::pr::{Seen, gh, invalid};
use crate::clock::ms_from_iso;
use crate::domains::git::ship::pr_buttons::repo_of;

/// The repository a PR is in.
pub(super) struct Repo<'a> {
    pub(super) host: &'a str,
    pub(super) repo: &'a str,
}

impl<'a> Repo<'a> {
    /// The repository of the PR at `url`.
    pub(super) fn of(url: &'a str) -> Result<Self, CaptainError> {
        let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
        // `host/o/r` where it is not github.com.
        let (host, repo) = match repo.split_once('/') {
            Some((host, rest)) if rest.contains('/') => (host, rest),
            _ => ("github.com", repo),
        };
        Ok(Self { host, repo })
    }

    pub(super) async fn ask(&self, path: &str, what: &str) -> Option<String> {
        let path = format!("repos/{}/{path}", self.repo);
        let out = gh(&["api", &path, "--hostname", self.host, "--jq", what]).await;
        Some(out.ok()?.stdout.trim().to_owned())
    }
}

/// When `sha` was pushed as the PR's newest commit. An agent commits, tests and only then pushes, so a
/// commit older than the person's words may still be one they never saw. None where GitHub does not
/// tell: the commit's own date has to do, or no order for such a PR would ever be carried out.
pub(super) async fn pushed(host: &str, seen: &Seen, sha: &str) -> Option<i64> {
    let (owner, repo) = (&seen.head_repository_owner, &seen.head_repository);
    let (owner, repo) = (&owner.as_ref()?.login, &repo.as_ref()?.name);
    let path = format!("repos/{owner}/{repo}/activity");
    let branch = format!("ref=refs/heads/{}", seen.head_ref_name);
    let of_it = format!(".[] | select(.after == \"{sha}\") | .timestamp");
    let get = ["api", "--method", "GET", &path, "--hostname", host];
    let what = ["-f", &branch, "-f", "per_page=100", "--jq", &of_it];
    let out = gh(&[&get[..], &what[..]].concat()).await.ok()?;
    // Newest first.
    ms_from_iso(out.stdout.lines().next()?.trim())
}
