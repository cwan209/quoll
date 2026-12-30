//! Whether a PR has work in it from after the person's order.

use std::path::Path;

use captain_protocol::CaptainError;

use super::pr::{Seen, gh, invalid};
use crate::clock::ms_from_iso;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::worktrees::before_main_came_in;

/// How many merges of the default branch one order may see: other PRs land while it waits.
const MOST_SOLVED: usize = 10;

/// The branch a PR goes into.
pub(super) struct Main<'a> {
    pub(super) host: &'a str,
    pub(super) repo: &'a str,
    name: &'a str,
}

impl<'a> Main<'a> {
    /// The branch `name` in the repository of the PR at `url`.
    pub(super) fn of(url: &'a str, name: &'a str) -> Result<Self, CaptainError> {
        let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
        // `host/o/r` where it is not github.com.
        let (host, repo) = match repo.split_once('/') {
            Some((host, rest)) if rest.contains('/') => (host, rest),
            _ => ("github.com", repo),
        };
        Ok(Self { host, repo, name })
    }

    pub(super) async fn ask(&self, path: &str, what: &str) -> Option<String> {
        let path = format!("repos/{}/{path}", self.repo);
        let out = gh(&["api", &path, "--hostname", self.host, "--jq", what]).await;
        Some(out.ok()?.stdout.trim().to_owned())
    }

    /// Whether all of the commit `sha` is on this branch. GitHub squashes a merge, so the commits of a merged PR
    /// themselves never get there: a solution for #216 made on top of the merged #215 cost another click on the same
    /// two PRs (real Claude, 12/30).
    async fn has(&self, sha: &str) -> Option<bool> {
        let new = format!("compare/{}...{sha}", self.name);
        if self.ask(&new, ".ahead_by").await? == "0" {
            return Some(true);
        }
        let merged = format!(
            "[.[] | select(.merged_at != null and .head.sha == \"{sha}\" and .base.ref == \"{}\")] | length",
            self.name
        );
        let prs = self.ask(&format!("commits/{sha}/pulls"), &merged).await?;
        Some(prs.parse::<u32>().is_ok_and(|n| n > 0))
    }

    /// The commit under `sha`, when `sha` is a merge of this branch with it.
    async fn brought_into(&self, sha: &str) -> Option<String> {
        let what = "[.commit.committer.date, .parents[].sha] | join(\" \")";
        let said = self.ask(&format!("commits/{sha}"), what).await?;
        let [_, first, second] = said.split(' ').collect::<Vec<_>>()[..] else {
            return None;
        };
        // Another branch would bring in work that they have not seen there. A task that solves the
        // conflicts of the person's own PR starts from main and merges the PR in: its parents stand
        // the other way round, and the person was asked again (real Claude, 12/26).
        for (merged, before) in [(second, first), (first, second)] {
            if self.has(merged).await? {
                return Some(before.to_owned());
            }
        }
        None
    }
}

/// Whether the PR's newest commit came after `since_ms`: the person has not seen it then. The
/// daemon's own merges of the default branch change nothing of what they saw, and an agent's are what
/// they asked for when they said to solve conflicts first (`solves`).
pub(super) async fn grew(
    home: &Path,
    url: &str,
    head: &Seen,
    (since_ms, solves): (i64, bool),
) -> Result<bool, CaptainError> {
    let main = Main::of(url, &head.base_ref_name)?;
    let mut sha = before_main_came_in(home, &head.head_ref_oid, since_ms);
    for _ in 0..MOST_SOLVED {
        // Made before the words and pushed 12 s after them, a solution cost one more click (real Claude,
        // 12/29): its date alone does not say that they saw it.
        if !solves || !is_later(&main, head, &sha, since_ms).await? {
            break;
        }
        let Some(before) = main.brought_into(&sha).await else {
            return Ok(true);
        };
        sha = before_main_came_in(home, &before, since_ms);
    }
    is_later(&main, head, &sha, since_ms).await
}

/// Whether `sha`, the newest commit of the PR or one under it, came after `since_ms`.
async fn is_later(
    main: &Main<'_>,
    head: &Seen,
    sha: &str,
    since_ms: i64,
) -> Result<bool, CaptainError> {
    let path = format!("repos/{}/commits/{sha}", main.repo);
    let date = ".commit.committer.date";
    let out = gh(&["api", &path, "--hostname", main.host, "--jq", date]).await?;
    if ms_from_iso(out.stdout.trim()).is_none_or(|t| t > since_ms) {
        return Ok(true);
    }
    // Under such a merge, one GitHub never had as the newest went out along with it.
    let pushed = pushed(main.host, head, sha).await;
    Ok(pushed.map_or(*sha != *head.head_ref_oid, |t| t > since_ms))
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
