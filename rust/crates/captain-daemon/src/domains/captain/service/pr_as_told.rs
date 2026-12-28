//! "可以合，但 #71 那句先改成 X": once it is changed the PR is merged without another question (Luke 12/27, on a
//! card). Two of nine needless cards of a day asked for that (real Claude). Nobody but them saw the change
//! then, so the small model gets it to read beside what they asked for (`pr_second_look.rs`). Without a
//! model, or where GitHub does not tell what changed, a card asks as before.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use captain_core::CaptainMessage;
use captain_core::domains::wiki::ArtifactListParams;
use captain_protocol::CaptainError;
use serde::Deserialize;

use super::Captain;
use super::pr::{Seen, gh, invalid, look, squeezed};
use super::pr_changed::standing;
use super::pr_green::since;
use crate::clock::ms_from_iso;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::push_to_pr::went_by_us;
use crate::domains::sources::pr_checks::{is_over, last_seen};
use crate::domains::sources::pr_status::pr_key_of;
use crate::domains::text::clip;

/// A change that is asked for today.
const RECENT_MS: i64 = 24 * 60 * 60 * 1000;
/// More than this is no sentence that was put right, and theirs to look at.
const MOST: usize = 6000;

/// GitHub says nothing of a commit's checks until the first one has begun.
const THEY_COME_MS: i64 = 90_000;

/// What Quoll put into a PR since they asked for a change in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    /// The commit with it.
    pub head: String,
    /// When it was pushed.
    at: i64,
    /// The files that differ, before and now.
    pub text: String,
}

#[derive(Debug, Deserialize)]
struct File {
    filename: String,
    #[serde(default)]
    patch: Option<String>,
}

/// `patch` without the line numbers, which move when the default branch comes in.
fn unnumbered(patch: &str) -> String {
    let line = |l: &str| match l.strip_prefix("@@ ").and_then(|r| r.split_once(" @@")) {
        Some((_, rest)) => format!("@@{rest}"),
        None => l.to_owned(),
    };
    patch.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// What differs between two states of a PR, each a list of its files. None when nothing does, when some
/// of it cannot be shown, or when it is too much.
fn differs(before: Vec<File>, now: Vec<File>) -> Option<String> {
    let by_name = |all: Vec<File>| -> BTreeMap<String, Option<String>> {
        let one = |f: File| (f.filename, f.patch.as_deref().map(unnumbered));
        all.into_iter().map(one).collect()
    };
    let (mut before, now) = (by_name(before), by_name(now));
    let mut out = String::new();
    for (name, patch) in now {
        let old = before.remove(&name);
        if patch.is_some() && old.as_ref() == Some(&patch) {
            continue;
        }
        let old = old.unwrap_or(Some("(not in the PR)".to_owned()))?;
        let _ = writeln!(out, "{name}, before:\n{old}\n{name}, now:\n{}", patch?);
    }
    for (name, old) in before {
        let _ = writeln!(
            out,
            "{name}, before:\n{}\n{name}, now: (not in the PR)",
            old?
        );
    }
    (!out.is_empty() && out.chars().count() <= MOST).then_some(out)
}

/// The PR's commit before the first push after `since_ms`, of `rows` "<when> <before> <after>", the newest
/// first. None when the newest push is not the one of `head`.
fn head_at(rows: &str, since_ms: i64, head: &str) -> Option<String> {
    let mut found = None;
    for (i, row) in rows.lines().enumerate() {
        let [at, before, after] = row.split(' ').collect::<Vec<_>>()[..] else {
            return None;
        };
        if i == 0 && after != head {
            return None;
        }
        if ms_from_iso(at)? <= since_ms {
            break;
        }
        found = Some(before.to_owned());
    }
    found
}

/// The PR's files at `sha`, beside the branch it goes into.
async fn files(host: &str, repo: &str, base: &str, sha: &str) -> Option<Vec<File>> {
    let path = format!("repos/{repo}/compare/{base}...{sha}");
    let what = "[.files[] | {filename, patch}]";
    let out = gh(&["api", &path, "--hostname", host, "--jq", what]).await;
    serde_json::from_str(&out.ok()?.stdout).ok()
}

async fn changed(url: &str, seen: &Seen, since_ms: i64) -> Result<Option<Change>, CaptainError> {
    let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
    // `host/o/r` where it is not github.com.
    let (host, repo) = match repo.split_once('/') {
        Some((host, rest)) if rest.contains('/') => (host, rest),
        _ => ("github.com", repo),
    };
    let (path, branch) = (
        format!("repos/{repo}/activity"),
        format!("ref=refs/heads/{}", seen.head_ref_name),
    );
    let get = ["api", "--method", "GET", &path, "--hostname", host, "-f"];
    let row = ".[] | \"\\(.timestamp) \\(.before) \\(.after)\"";
    let what = [branch.as_str(), "-f", "per_page=100", "--jq", row];
    let rows = gh(&[&get[..], &what[..]].concat()).await?.stdout;
    let Some(old) = head_at(rows.trim(), since_ms, &seen.head_ref_oid) else {
        return Ok(None);
    };
    let base = &seen.base_ref_name;
    let (before, now) = tokio::join!(
        files(host, repo, base, &old),
        files(host, repo, base, &seen.head_ref_oid)
    );
    let text = before.zip(now).and_then(|(b, n)| differs(b, n));
    Ok(text.map(|text| Change {
        head: seen.head_ref_oid.clone(),
        at: (rows.split(' ').next().and_then(ms_from_iso)).unwrap_or(since_ms),
        text,
    }))
}

impl Captain {
    /// What Quoll changed in the PR at `url` since the person asked for a change in it, when that is the
    /// last thing that came into it.
    pub(super) async fn changed_as_told(
        &self,
        url: &str,
        items: &[CaptainMessage],
        own: bool,
    ) -> Result<Option<Change>, CaptainError> {
        let Some((asked, _)) = standing(items, url) else {
            return Ok(None);
        };
        if self.rt.clock.now_ms() - asked > RECENT_MS {
            return Ok(None);
        }
        let seen = look(url).await?;
        if !own && !went_by_us(&self.opts.home, &seen.head_ref_oid) {
            return Ok(None);
        }
        changed(url, &seen, asked).await
    }

    /// What the news that a task is done says when its PR is one the person wanted changed: Quoll had
    /// written "改好、检查通过后再合" and put up a card all the same (real Claude, 12/27).
    pub(super) fn was_to_change(&self, task_id: &str) -> Result<String, CaptainError> {
        if !self.rt.config.flag("CAPTAIN_MERGE_READER") {
            return Ok(String::new());
        }
        let found = self.store.query(|c| {
            let prs = c.artifact_list(&ArtifactListParams {
                root_id: Some(task_id.to_owned()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            let (items, _) = since(c)?;
            for a in prs {
                if let Some((_, words)) = standing(&items, &a.ref_)
                    && !is_over(c, &a.ref_)?
                {
                    return Ok(words.into_iter().next().map(|w| (a.ref_, w)));
                }
            }
            Ok(None)
        })?;
        Ok(found.map_or(String::new(), |(url, words)| {
            format!(
                "\nThe person wanted this change in {url}: \"{}\". If they also told you to merge it, before that or with it, put up no card: once its checks have passed run `capi captain pr merge {url} --words '<the words that said to merge>'`. It reads the change beside what they asked for. Ask on a card only when it refuses.",
                clip(&squeezed(&words), 200)
            )
        }))
    }

    /// Whether the checks of `change` are to be waited for: a repository without any never reports one.
    pub(super) fn is_checked(&self, url: &str, change: &Change) -> Result<bool, CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        let seen = self.store.query(|c| last_seen(c, &key))?;
        let none = seen.is_some_and(|s| s.head_sha == change.head && s.checks.is_none());
        Ok(!none || self.rt.clock.now_ms() - change.at < THEY_COME_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, patch: &str) -> File {
        File {
            filename: name.into(),
            patch: Some(patch.into()),
        }
    }

    #[test]
    fn only_what_differs_is_shown() {
        let bell = |n: u8, t: &str| file("bell.md", &format!("@@ -0,0 +{n} @@ Bell\n+{t}"));
        let lamp = |n: u8| file("lamp.md", &format!("@@ -{n} +{n} @@\n+On."));
        let got = differs(
            vec![bell(1, "Office."), lamp(1)],
            vec![bell(1, "Hall."), lamp(9)],
        );
        let want = "bell.md, before:\n@@ Bell\n+Office.\nbell.md, now:\n@@ Bell\n+Hall.\n";
        assert_eq!(got.as_deref(), Some(want));
        assert_eq!(differs(vec![lamp(1)], vec![lamp(9)]), None);
        // A new file and one that is gone are told; a picture and a long change are for the person.
        let new = differs(vec![lamp(1)], vec![bell(1, "Hall.")]).unwrap();
        assert!(new.contains("bell.md, before:\n(not in the PR)"), "{new}");
        assert!(new.contains("lamp.md, now: (not in the PR)"), "{new}");
        let picture = File {
            filename: "a.png".into(),
            patch: None,
        };
        assert_eq!(differs(vec![], vec![picture]), None);
        assert_eq!(differs(vec![], vec![bell(1, &"x".repeat(MOST))]), None);
    }

    #[test]
    fn it_begins_at_the_commit_they_spoke_of() {
        let rows = "2026-12-27T22:30:00Z b c\n2026-12-27T22:20:00Z a b\n2026-12-27T22:00:00Z 0 a";
        let at = ms_from_iso("2026-12-27T22:17:00Z").unwrap();
        assert_eq!(head_at(rows, at, "c").as_deref(), Some("a"));
        assert_eq!(head_at(rows, at, "d"), None);
        let late = ms_from_iso("2026-12-27T22:40:00Z").unwrap();
        assert_eq!(head_at(rows, late, "c"), None);
        assert_eq!(head_at("", at, "c"), None);
    }
}
