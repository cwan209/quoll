//! "可以合，但 #71 那句先改成 X": once it is changed the PR is merged without another question (Luke 12/27, on a
//! card). Two of nine needless cards of a day asked for that (real Claude). Nobody but them saw the change
//! then, so the small model gets it to read beside what they asked for (`pr_second_look.rs`). Without a
//! model, or where GitHub does not tell what changed, a card asks as before.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use captain_core::domains::tasks::TaskTreeParams;
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{CaptainMessage, Core};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::Captain;
use super::pr::{Seen, gh, invalid, look, spoken, squeezed};
use super::pr_changed::{first_wish, of_this_one, standing};
use super::pr_excerpt::excerpt;
use super::pr_green::since;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::speaks_of;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::push_to_pr::{is_opened_by_us, went_by_us};
use crate::domains::sources::pr_checks::{is_over, last_seen};
use crate::domains::sources::pr_status::pr_key_of;
use crate::domains::text::clip;

/// A change that is asked for today.
const RECENT_MS: i64 = 24 * 60 * 60 * 1000;
/// More than this is theirs to look at. A new column with its test had 6500: "#44 等新列加好" was never read
/// again, and cost one more click (real Claude, 12/29).
const MOST: usize = 12_000;

/// GitHub names no more files than this in a comparison, and does not say that there are others.
const LISTED: usize = 300;

/// GitHub says nothing of a commit's checks until the first one has begun.
const THEY_COME_MS: i64 = 90_000;

/// How `pr_promised.rs` ends when it knows no promise in the words.
pub(super) const ASKS_THEN: &str = "tell them in a few words that a card asks them when it is done";
const READ_THEN: &str = "Not kept, and announce no card: these words are read again once the change is in. If they said that this PR may be merged with it, say in one line that you merge it once it is changed and checked. The news that it is done says what to run. When they want to see it first, or did not say what it should become, say that you show it to them";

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
    if before.len().max(now.len()) >= LISTED {
        return None;
    }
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
        let (old, new) = excerpt(&old, &patch?);
        let _ = writeln!(out, "{name}, before:\n{old}\n{name}, now:\n{new}");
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
        // Where the branch was made there is nothing before: GitHub was asked for "main...0000000" (real Claude,
        // 12/30). What it was made with is the oldest state.
        if before.chars().any(|c| c != '0') {
            found = Some(before.to_owned());
        }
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

/// When Quoll began to add to its own open PR at `url`: the first task put below that PR's own since it was
/// opened, of a day. "备份那页可以进，不过先改成十四天" names no PR, and no pattern knows it (3 of 3, real
/// Claude, 12/28); Quoll read it, and that task says of which PR it is.
fn added_to(c: &Core, url: &str, now_ms: i64) -> Result<Option<String>, CaptainError> {
    let prs = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let Some(pr) = (prs.into_iter()).find(|a| a.created_by == "system" && a.ref_ == url) else {
        return Ok(None);
    };
    if !is_opened_by_us(c, &pr)? {
        return Ok(None);
    }
    let tree = c.task_tree(&TaskTreeParams {
        root_id: Some(pr.task_id.clone()),
        include_archived: Some(true),
        ..TaskTreeParams::default()
    })?;
    let recent = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= RECENT_MS);
    let begun = tree.nodes.into_iter().map(|n| n.task);
    let begun = begun.filter(|t| t.id != pr.task_id && t.created_at > pr.created_at);
    Ok(begun.map(|t| t.created_at).filter(|at| recent(at)).min())
}

/// "#41" or the address of one.
fn names_a_pr(text: &str) -> bool {
    let numbered = |t: &str| t.starts_with(|c: char| c.is_ascii_digit());
    text.split('#').skip(1).any(numbered) || text.split("/pull/").skip(1).any(numbered)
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
        let now = self.rt.clock.now_ms();
        // "2 #17 能合，不过那句太啰嗦，就写 No orders." has no word for a change that a pattern of `standing`
        // knows, and the PR's own task made it (real Claude, 12/29).
        let wished = standing(items, url)
            .into_iter()
            .chain(first_wish(items, url));
        let named = (wished.map(|(at, _)| at))
            .filter(|at| now - at <= RECENT_MS)
            .min();
        // Into another one than its own Quoll pushes only for a message that names it.
        let known = [url.to_owned()].into();
        let first = (items.iter().filter(|m| !own && spoken(m, items)))
            .filter(|m| speaks_of(&m.body, url, &known))
            .filter_map(|m| ms_from_iso(&m.created_at))
            .filter(|at| now - at <= RECENT_MS);
        let named = named.into_iter().chain(first).min();
        let added = self.store.query(|c| added_to(c, url, now))?;
        // Of both the older one: then no change goes unseen.
        let Some(asked) = (named.into_iter())
            .chain(added.as_deref().and_then(ms_from_iso))
            .min()
        else {
            return Ok(None);
        };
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
        let now = self.rt.clock.now_ms();
        let found = self.store.query(|c| {
            let prs = c.artifact_list(&ArtifactListParams {
                root_id: Some(task_id.to_owned()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            let (items, _) = since(c)?;
            for a in prs {
                if is_over(c, &a.ref_)? {
                    continue;
                }
                let of_it = of_this_one(c, items.clone(), &a.ref_)?;
                let named = standing(&of_it, &a.ref_)
                    .or_else(|| first_wish(&of_it, &a.ref_))
                    .and_then(|(_, w)| w.into_iter().next());
                let known = [a.ref_.clone()].into();
                let ours = is_opened_by_us(c, &a)?;
                let named = named.or_else(|| {
                    let theirs = |m: &&CaptainMessage| {
                        !ours && spoken(m, &of_it) && speaks_of(&m.body, &a.ref_, &known)
                    };
                    of_it.iter().rev().find(theirs).map(|m| m.body.clone())
                });
                let words = match (named, added_to(c, &a.ref_, now)?) {
                    (None, Some(at)) => items
                        .iter()
                        .filter(|m| m.created_at <= at && spoken(m, &items))
                        .max_by(|a, b| a.created_at.cmp(&b.created_at))
                        .map(|m| m.body.clone()),
                    (named, _) => named,
                };
                if let Some(words) = words {
                    return Ok(Some((a.ref_, words)));
                }
            }
            Ok(None)
        })?;
        Ok(found.map_or(String::new(), |(url, words)| {
            format!(
                "\nThe person wrote before this change in {url}: \"{}\". If they also told you to merge it, before that or with it, put up no card: once its checks have passed run `capi captain pr merge {url} --words '<the words that said to merge>'`. It reads the change beside what they asked for. Ask on a card only when it refuses.",
                clip(&squeezed(&words), 200)
            )
        }))
    }

    /// `no`, said to words that no pattern knows as a promise to merge the task's PR. A model reads them
    /// once the change is in, so a card announced now asks what they have said (8 of 9, real Claude, 12/28).
    pub(super) fn read_later(&self, no: CaptainError, task_id: &str, words: &str) -> CaptainError {
        let unknown = no.body.message.ends_with(ASKS_THEN);
        if !unknown || !self.rt.config.flag("CAPTAIN_MERGE_READER") {
            return no;
        }
        let open = self.store.query(|c| {
            // Their own PR is none of the task's before the change is pushed to it: 8 of 8 orders got a
            // card announced, and 5 were then merged without one (real Claude, 12/28).
            let task = c.task_get(task_id)?.task.task;
            if [words, &task.title, &task.brief]
                .into_iter()
                .any(names_a_pr)
            {
                return Ok(true);
            }
            let prs = c.artifact_list(&ArtifactListParams {
                root_id: Some(task_id.to_owned()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            for a in prs {
                if a.created_by == "system" && !is_over(c, &a.ref_)? {
                    return Ok(true);
                }
            }
            Ok(false)
        });
        if !open.unwrap_or_default() {
            return no;
        }
        CaptainError::new(ErrorCode::Forbidden, READ_THEN)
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
    fn a_pr_is_named_by_number_or_address() {
        assert!(names_a_pr("Shorten the page (PR: #41)"));
        assert!(names_a_pr("see https://github.com/acme/app/pull/41"));
        assert!(!names_a_pr(
            "# Heading, and the #first part of /pull/requests"
        ));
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
        // Beyond these there may be a change that nobody would see.
        let many = |t: &str| (0..LISTED).map(|_| file("a.md", t)).collect();
        assert_eq!(differs(many("a"), many("b")), None);
        assert_eq!(differs(vec![], vec![bell(1, &"x".repeat(MOST))]), None);
    }

    #[test]
    fn it_begins_at_the_commit_they_spoke_of() {
        let rows = "2026-12-27T22:30:00Z b c\n2026-12-27T22:20:00Z a b\n2026-12-27T22:00:00Z 0 a";
        let at = ms_from_iso("2026-12-27T22:17:00Z").unwrap();
        assert_eq!(head_at(rows, at, "c").as_deref(), Some("a"));
        assert_eq!(head_at(rows, at, "d"), None);
        let before_all = ms_from_iso("2026-12-27T21:00:00Z").unwrap();
        assert_eq!(head_at(rows, before_all, "c").as_deref(), Some("a"));
        let late = ms_from_iso("2026-12-27T22:40:00Z").unwrap();
        assert_eq!(head_at(rows, late, "c"), None);
        assert_eq!(head_at("", at, "c"), None);
    }
}
