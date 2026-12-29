//! An order to merge a PR of Quoll that stood on another one. Once that is merged, `ship/stack.rs`
//! brings the default branch in and points it there, up to a minute later. "Merge the rest" came in
//! between and was refused, and nobody told Quoll when it could go on (real Claude, 12/25).

use std::sync::LazyLock;
use std::time::Duration;

use captain_protocol::{CaptainError, ErrorCode};
use regex::Regex;
use serde::Deserialize;
use tokio::time::{Instant, sleep};

use super::pr::{Seen, conflict, gh, look};
use super::pr_github::default_branch;
use super::pr_solved::is_theirs;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::pr_refresh::api_path;
use crate::domains::git::worktrees::is_task_branch;

/// Under the two minutes after which Claude gives up on a command.
const PATIENCE: Duration = Duration::from_secs(90);
/// For GitHub to say whether a PR conflicts with its new base.
const WORKS_OUT: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_secs(2);

/// `seen`, or the PR as it is once it goes against another branch than that of a merged PR.
pub(super) async fn pointed_at_main(
    url: &str,
    seen: Seen,
    own: bool,
) -> Result<Seen, CaptainError> {
    if !own {
        return theirs_at_main(url, seen).await;
    }
    let below = seen.base_ref_name.clone();
    if !is_task_branch(&below) {
        return Ok(seen);
    }
    if !is_merged(url, &below).await? {
        return Err(conflict(format!(
            "it stands on the PR of {below}, which is not merged yet: merge that one first, then this one with the same words"
        )));
    }
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        sleep(PAUSE).await;
        let now = look(url).await?;
        if now.base_ref_name != below {
            return Ok(now);
        }
    }
    Err(conflict(
        "the PR below it was merged, and Quoll is still bringing the default branch into this one: \
         tell the person it follows, and run this again with the same words in a few minutes. If its \
         task is open again, its agent resolves a conflict first"
            .to_owned(),
    ))
}

/// The person's own PR stood on another one that is merged. A click on "merge #53" was refused three times
/// for it, and two messages, a task and two more cards followed (real Claude, 12/29). Its base is set
/// to the default branch, as GitHub does by itself where merged branches are deleted. A colleague's stays.
async fn theirs_at_main(url: &str, seen: Seen) -> Result<Seen, CaptainError> {
    let below = seen.base_ref_name.clone();
    if ["main", "master"].contains(&&*below) || !is_theirs(url).await {
        return Ok(seen);
    }
    let main = default_branch(url).await?;
    if main == below || lives_on(url, &below).await? {
        return Ok(seen);
    }
    match prs_from(url, &below).await?.as_slice() {
        [one] if one.state == "OPEN" => {
            return Err(conflict(format!(
                "it stands on {}, which is not merged yet: that one goes first, and then this one with the same words",
                one.url
            )));
        }
        [one] if one.state == "MERGED" && one.base_ref_name == main => {}
        _ => return Ok(seen),
    }
    let (path, field) = (api_path(url), format!("base={main}"));
    gh(&["api", "-X", "PATCH", &path, "-f", &field, "--silent"]).await?;
    tracing::info!(
        url,
        below,
        main,
        "the PR below is merged, this one goes there now"
    );
    // GitHub works out anew whether it conflicts, and refuses a merge meanwhile.
    let end = Instant::now() + WORKS_OUT;
    while Instant::now() < end {
        let known = gh(&["pr", "view", url, "--json", "mergeable"]).await?;
        if !known.stdout.contains("UNKNOWN") {
            break;
        }
        sleep(PAUSE).await;
    }
    look(url).await
}

/// Whether PRs go into `branch` for good, as they do into `develop`: by its name, or as another one was merged
/// there. After one release, a PR for `develop` was pointed at `main` and merged with all that was unreleased, and
/// while a release was open, that was "to go first" (exploratory TQ173, 12/30).
async fn lives_on(url: &str, branch: &str) -> Result<bool, CaptainError> {
    static LASTING: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:dev|devel|develop|development|next|staging|stage|test|testing|qa|uat|prod|production|trunk|(?:release|releases|hotfix)(?:[/-].+)?|v?\d+(?:\.[\dx]+)+)$",
        )
        .ok()
    });
    if LASTING.as_ref().is_some_and(|r| r.is_match(branch)) {
        return Ok(true);
    }
    let repo = repo_of(url).unwrap_or_default();
    let list = ["pr", "list", "--repo", repo, "--base", branch];
    let more = ["--state", "merged", "--limit", "1", "--json", "url"];
    let out = gh(&[&list[..], &more].concat()).await?;
    let merged: Vec<serde_json::Value> = serde_json::from_str(&out.stdout).map_err(|_| unread())?;
    Ok(!merged.is_empty())
}

fn unread() -> CaptainError {
    CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Below {
    url: String,
    state: String,
    base_ref_name: String,
}

/// The PR from `branch` that the one at `url` stood on, once it is merged; None also when nobody can say.
pub(super) async fn merged_below(url: &str, branch: &str) -> Option<String> {
    if ["", "main", "master"].contains(&branch) || lives_on(url, branch).await.ok()? {
        return None;
    }
    match prs_from(url, branch).await.ok()?.as_slice() {
        [one] if one.state == "MERGED" => Some(one.url.clone()),
        _ => None,
    }
}

/// Every PR there has been from `branch`.
async fn prs_from(url: &str, branch: &str) -> Result<Vec<Below>, CaptainError> {
    let repo = repo_of(url).unwrap_or_default();
    let list = ["pr", "list", "--repo", repo, "--head", branch];
    let more = ["--state", "all", "--json", "url,state,baseRefName"];
    let out = gh(&[&list[..], &more].concat()).await?;
    serde_json::from_str(&out.stdout).map_err(|_| unread())
}

async fn is_merged(url: &str, branch: &str) -> Result<bool, CaptainError> {
    let repo = repo_of(url).unwrap_or_default();
    let list = ["pr", "list", "--repo", repo, "--head", branch];
    let out = gh(&[&list[..], &["--state", "merged", "--json", "url"]].concat()).await?;
    let merged: Vec<serde_json::Value> = serde_json::from_str(&out.stdout).map_err(|_| unread())?;
    Ok(!merged.is_empty())
}
