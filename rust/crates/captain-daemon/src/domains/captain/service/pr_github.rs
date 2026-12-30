//! What `captain.pr` asks GitHub and does there (`pr.rs`), with the person's `gh` login.

use std::collections::BTreeMap;

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use crate::domains::git::cmd::{GhOptions, run_gh};
use crate::domains::git::ship::pr_buttons::{How, failed, repo_of};
use crate::domains::proc::Output;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Seen {
    pub(super) state: String,
    pub(super) title: String,
    pub(super) is_draft: bool,
    pub(super) head_ref_oid: String,
    pub(super) base_ref_name: String,
    #[serde(default)]
    pub(super) head_ref_name: String,
    /// Of the repository it comes from, a fork maybe. None once that is deleted.
    #[serde(default)]
    pub(super) head_repository: Option<Named>,
    #[serde(default)]
    pub(super) head_repository_owner: Option<Login>,
    #[serde(default)]
    status_check_rollup: Option<Vec<Check>>,
}

/// GitHub's word on one check: of its own kind, or a commit status.
#[derive(Debug, Deserialize)]
pub(super) struct Check {
    conclusion: Option<String>,
    state: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context: Option<String>,
}

impl Check {
    fn word(&self) -> &str {
        let said = self.conclusion.as_deref().filter(|w| !w.is_empty());
        said.or(self.state.as_deref()).unwrap_or_default()
    }

    pub(super) fn has_failed(&self) -> bool {
        // REST writes it in small letters.
        FAILED.iter().any(|f| f.eq_ignore_ascii_case(self.word()))
    }

    pub(super) fn called(&self) -> &str {
        let name = self.name.as_deref().or(self.context.as_deref());
        name.unwrap_or_default()
    }
}

impl Seen {
    pub(super) fn all_checks(&self) -> &[Check] {
        self.status_check_rollup.as_deref().unwrap_or_default()
    }

    /// How the checks stand right now, in the words a source has for it; `None` without any.
    pub(super) fn checks(&self) -> Option<&'static str> {
        let all = self.all_checks();
        let runs = |c: &Check| ["", "PENDING", "EXPECTED"].contains(&c.word());
        if all.is_empty() {
            None
        } else if all.iter().any(Check::has_failed) {
            Some("FAILURE")
        } else if all.iter().any(runs) {
            Some("PENDING")
        } else {
            Some("SUCCESS")
        }
    }
}

const FAILED: [&str; 6] = [
    "FAILURE",
    "ERROR",
    "TIMED_OUT",
    "CANCELLED",
    "ACTION_REQUIRED",
    "STARTUP_FAILURE",
];

#[derive(Debug, Deserialize)]
pub(super) struct Named {
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Login {
    pub(super) login: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    default_branch_ref: Branch,
}

#[derive(Debug, Deserialize)]
struct Branch {
    name: String,
}

pub(super) fn invalid(msg: &str) -> CaptainError {
    CaptainError::new(ErrorCode::Validation, msg)
}

pub(super) fn conflict(msg: String) -> CaptainError {
    CaptainError::new(ErrorCode::Conflict, msg)
}

pub(super) async fn gh(args: &[&str]) -> Result<Output, CaptainError> {
    let out = Box::pin(run_gh(args, &GhOptions::default())).await;
    if out.code == 0 {
        Ok(out)
    } else {
        Err(failed(&out))
    }
}

pub(super) async fn look(url: &str) -> Result<Seen, CaptainError> {
    let fields = "state,title,isDraft,headRefOid,baseRefName,headRefName,headRepository,headRepositoryOwner,statusCheckRollup";
    let out = gh(&["pr", "view", url, "--json", fields]).await?;
    serde_json::from_str(&out.stdout)
        .map_err(|_| CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read"))
}

/// The open PRs of the repository of the one at `url`, with their titles; none when there are too many to be meant.
pub(super) async fn open_prs(url: &str) -> Result<BTreeMap<String, String>, CaptainError> {
    #[derive(Deserialize)]
    struct Open {
        url: String,
        #[serde(default)]
        title: String,
    }
    const MANY: usize = 10;
    let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
    let limit = MANY.to_string();
    let args = ["pr", "list", "--repo", repo, "--state", "open"];
    let out = gh(&[&args[..], &["--json", "url,title", "--limit", &limit]].concat()).await?;
    let prs: Vec<Open> = serde_json::from_str(&out.stdout)
        .map_err(|_| CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read"))?;
    let all = prs.len() < MANY;
    Ok(prs
        .into_iter()
        .filter(|_| all)
        .map(|p| (p.url, p.title))
        .collect())
}

/// The branch that PRs of the repository of `url` go into.
pub(super) async fn default_branch(url: &str) -> Result<String, CaptainError> {
    let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
    let about = gh(&["repo", "view", repo, "--json", "defaultBranchRef"]).await?;
    let found: Repo = serde_json::from_str(&about.stdout)
        .map_err(|_| CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read"))?;
    Ok(found.default_branch_ref.name)
}

/// Merges `url` the way its repository does; whether it is merged now (a merge queue takes longer).
/// Quoll opens its own PRs as drafts (`own`), so the order to merge one makes it ready too.
pub(super) async fn merge(url: &str, seen: &Seen, own: bool) -> Result<bool, CaptainError> {
    let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
    let fields = "viewerDefaultMergeMethod,defaultBranchRef";
    let about = gh(&["repo", "view", repo, "--json", fields]).await?.stdout;
    let (Some(how), Ok(r)) = (How::of(&about), serde_json::from_str::<Repo>(&about)) else {
        return Err(CaptainError::new(
            ErrorCode::Internal,
            "GitHub did not say how this repository merges PRs",
        ));
    };
    if r.default_branch_ref.name != seen.base_ref_name {
        // It would go into another PR's branch and nowhere else, and still read as merged.
        return Err(conflict(format!(
            "this PR would be merged into {}, not into {}: tell the person and leave it to them",
            seen.base_ref_name, r.default_branch_ref.name
        )));
    }
    if seen.is_draft {
        if !own {
            return Err(conflict(
                "this PR is a draft that Quoll did not open: tell the person and leave it to them"
                    .to_owned(),
            ));
        }
        gh(&["pr", "ready", url]).await?;
    }
    let sha = seen.head_ref_oid.as_str();
    let done = gh(&["pr", "merge", url, how.flag(), "--match-head-commit", sha]).await;
    // One that timed out may have merged it.
    let merged = look(url).await.is_ok_and(|s| s.state == "MERGED");
    if !merged {
        done?;
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_the_checks_stand_right_now() {
        let checks = |rollup: &str| {
            let seen = format!(
                r#"{{"state":"OPEN","title":"","isDraft":false,"headRefOid":"a","baseRefName":"main","statusCheckRollup":{rollup}}}"#
            );
            serde_json::from_str::<Seen>(&seen).unwrap().checks()
        };
        let (good, runs) = (
            r#"{"conclusion":"SUCCESS"}"#,
            r#"{"conclusion":"","status":"QUEUED"}"#,
        );
        assert_eq!(checks("null"), None);
        assert_eq!(checks("[]"), None);
        assert_eq!(checks(&format!("[{good}]")), Some("SUCCESS"));
        assert_eq!(checks(&format!("[{good},{runs}]")), Some("PENDING"));
        assert_eq!(checks(r#"[{"state":"PENDING"}]"#), Some("PENDING"));
        let failed = format!(r#"[{runs},{{"conclusion":"TIMED_OUT"}}]"#);
        assert_eq!(checks(&failed), Some("FAILURE"));
    }
}
