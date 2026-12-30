//! The card "@gate reported a failure, and its agent changed nothing" once that is dealt with on
//! GitHub: it closed only with the PR (exploratory test, 12/30). Such a gate need not be a check, so
//! green checks say nothing about it.

use captain_core::Ask;
use serde::Deserialize;
use serde_json::Value;

use super::answered::is_answered;
use crate::domains::sources::bots::{Report, report_of};
use crate::domains::sources::github_pr::{PrComment, PrItem};

/// The app whose report shipping's card is about; `about` is what stands after "Its PR needs you".
fn app_in(about: &str) -> Option<&str> {
    let line = about.lines().next()?;
    let is_end = |c: char| !(c.is_ascii_alphanumeric() || c == '-');
    let login = |s: &'_ str| s.find(is_end).unwrap_or(s.len());
    if let Some(rest) = line.strip_prefix('@') {
        let (who, said) = rest.split_at(login(rest));
        return said.starts_with(" reported a failure").then_some(who);
    }
    let rest = [": new comment by @", ": new review by @"]
        .iter()
        .find_map(|w| Some(line.split_once(w)?.1))?;
    Some(&rest[..login(rest)])
}

/// What a report is about: its first words. One app (`github-actions`) writes for many tools, and
/// the coverage says nothing about the quality gate.
fn subject(c: &PrComment) -> Option<[String; 2]> {
    let mut hidden = false;
    let text = c.body.lines().find(|l| {
        let l = l.trim();
        let skip = hidden || l.starts_with("<!--");
        hidden = skip && !l.contains("-->");
        !skip && l.chars().any(char::is_alphabetic)
    })?;
    let mut words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().any(char::is_alphabetic))
        .map(str::to_lowercase);
    Some([words.next()?, words.next()?])
}

/// Why the card `a` about an app's report has nothing left to ask, by the PR as last polled: the app
/// says since that all is well, or the person answered it there.
pub(super) fn dealt_with(a: &Ask, about: &str, snapshot: &Value) -> Option<&'static str> {
    let who = app_in(about)?;
    let mut pr = PrItem::deserialize(snapshot).ok()?;
    // An agent writes under the same login, and what it said before the card did not settle it.
    let viewer = pr.viewer.clone();
    let after = |c: &PrComment| c.at.as_deref().is_some_and(|at| at > a.created_at.as_str());
    pr.comments.retain(|c| c.author != viewer || after(c));
    let mut reports: Vec<(&PrComment, Report)> = pr
        .comments
        .iter()
        .filter(|c| c.author == who)
        .filter_map(|c| Some((c, report_of(c, &pr)?)))
        .collect();
    reports.sort_by(|(x, _), (y, _)| x.at.cmp(&y.at));
    // The report itself is out of sight when only later ones are left of the last comments.
    if reports.first().is_none_or(|(c, _)| after(c)) {
        return None;
    }
    let left: Vec<&PrComment> = reports
        .iter()
        .enumerate()
        .filter(|(i, (c, report))| {
            let again = |(later, _): &(&PrComment, Report)| subject(later) == subject(c);
            *report == Report::Trouble
                && (subject(c).is_none() || !reports[i + 1..].iter().any(again))
        })
        .map(|(_, (c, _))| *c)
        .collect();
    if left.is_empty() {
        return Some("has no failure from that program any more");
    }
    let seen = serde_json::to_value(&pr).ok()?;
    left.iter()
        .all(|c| is_answered(&c.url, &seen))
        .then_some("has an answer to that report")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOLD: &str = "@gate reported a failure, and its agent changed nothing.\nReopen";

    /// Whether the card made at minute 5 closes, with comments of `(minute, author, text)`.
    fn closes(about: &str, said: &[(u8, &str, &str)]) -> bool {
        let card: Ask = serde_json::from_value(json!({
            "id": "a_1", "seq": 1, "author": "system", "kind": "event", "state": "open",
            "body": about, "routeTo": "user", "createdAt": "2026-12-30T00:05:00.000Z",
        }))
        .unwrap();
        let comments: Vec<Value> = said
            .iter()
            .map(|(m, who, text)| {
                json!({"id": m.to_string(), "kind": "comment", "author": who, "association": "NONE",
                    "bot": *who == "gate", "trusted": false, "url": format!("https://x.test/{m}"),
                    "at": format!("2026-12-30T00:0{m}:00Z"), "body": text})
            })
            .collect();
        let pr = json!({"repo": "acme/app", "number": 7, "url": "https://x.test", "title": "Fix it",
            "author": "luke", "viewer": "luke", "state": "OPEN", "draft": false, "headRef": "f",
            "headSha": "abc", "mergeable": "MERGEABLE", "reviewDecision": null,
            "checks": "SUCCESS", "comments": comments});
        dealt_with(&card, about, &pr).is_some()
    }

    #[test]
    fn it_goes_once_the_app_says_that_all_is_well() {
        let bad = (1, "gate", "## Quality Gate Result\nError");
        assert!(!closes(TOLD, &[bad]), "green checks say nothing about it");
        let good = (6, "gate", "## Quality gate result\nOK");
        assert!(closes(TOLD, &[bad, good]));
        assert!(!closes(TOLD, &[bad, (6, "gate", "Coverage 81%")]));
        assert!(!closes(TOLD, &[good]), "the report is out of sight");
        let again = (7, "gate", "## Quality Gate Result\nError");
        assert!(!closes(TOLD, &[bad, good, again]));
        // The same comment, written over.
        assert!(closes(TOLD, &[(1, "gate", "## Quality Gate Result\nOK")]));
        let marked = |m, text| (m, "gate", text);
        let old = marked(1, "<!-- gate:1 -->\nQuality gate failed");
        assert!(closes(
            TOLD,
            &[old, marked(6, "<!-- gate:2 -->\nQuality gate passed")]
        ));
        assert!(!closes(
            TOLD,
            &[old, marked(6, "<!-- gate:1 -->\nPreview is ready")]
        ));
    }

    #[test]
    fn it_goes_once_the_person_answered_the_app() {
        let bad = (1, "gate", "Quality gate failed");
        assert!(closes(TOLD, &[bad, (6, "luke", "@gate a false alarm")]));
        assert!(closes(TOLD, &[bad, (6, "luke", "A false alarm")]));
        assert!(
            !closes(TOLD, &[bad, (3, "luke", "@gate looking")]),
            "its agent"
        );
        assert!(!closes(TOLD, &[bad, (6, "ana", "@gate why?")]));
        let ana = (2, "ana", "Why this way?");
        assert!(!closes(TOLD, &[ana, bad, (6, "luke", "@ana because")]));
        let new = (7, "gate", "Quality gate failed");
        assert!(!closes(TOLD, &[bad, (6, "luke", "@gate no"), new]));
    }

    #[test]
    fn both_cards_about_a_report_name_the_app() {
        let twice = "PR acme/app.js#7: new comment by @gate. Reopen the task";
        assert_eq!(app_in(twice), Some("gate"));
        assert_eq!(app_in(TOLD), Some("gate"));
        for other in [
            "an automatic check reported a failure, and its agent changed nothing.",
            "@ana asked for changes, and its agent changed nothing.",
            "its CI fails, and its agent changed nothing.",
        ] {
            assert_eq!(app_in(other), None, "{other}");
        }
        assert!(!closes(
            "PR acme/app#7: new review by @ana. Reopen",
            &[(1, "ana", "No")]
        ));
    }
}
