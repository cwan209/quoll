//! A PR's address on a card becomes a link with its number and title. "Merge these 5 PRs?" over five
//! addresses did not say what would go in, and the fifth was cut off (real Claude, 12/25).

use std::collections::BTreeSet;

use super::card::Card;
use crate::views::captain::mention::Target;
use crate::views::captain::refs::link;

/// Whether `c` has an address that a name could stand for.
#[must_use]
pub fn wants(c: &Card) -> bool {
    let asked = c.asked.iter();
    let mut asked = asked.flat_map(|a| [&a.question, &a.context, &a.notes]);
    asked.any(|t| t.contains("/pull/")) || c.body.iter().any(|t| t.contains("/pull/"))
}

/// Puts the names into what an agent asks. What a permission runs stays as it is.
pub fn name(c: &mut Card, prs: &[Target]) {
    let Some(a) = &mut c.asked else {
        return;
    };
    let texts = [&mut a.question, &mut a.context, &mut a.notes];
    let repos: BTreeSet<String> = texts.iter().flat_map(|t| repos_in(t)).collect();
    for text in texts {
        *text = named(text, prs, &repos);
    }
}

/// The repositories, as `owner/repo`, whose pull requests `text` has the address of.
fn repos_in(text: &str) -> impl Iterator<Item = String> {
    text.split("https://github.com/")
        .skip(1)
        .filter_map(repo_of)
}

fn repo_of(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (parts.next() == Some("pull")).then(|| format!("{owner}/{repo}"))
}

/// "#1 Kits", with the repository in front where the card is about several: two PRs of two
/// repositories were both "#1" (real Claude, 12/27).
fn label(p: &Target, repos: &BTreeSet<String>) -> String {
    let short = |r: &str| r.rsplit('/').next().unwrap_or_default().to_owned();
    let path = p.url.strip_prefix("https://github.com/");
    let Some(repo) = path.and_then(repo_of).filter(|_| repos.len() > 1) else {
        return p.label.clone();
    };
    let alike = repos.iter().filter(|r| short(r) == short(&repo)).count() > 1;
    let repo = if alike { repo } else { short(&repo) };
    format!("{repo}{}", p.label)
}

fn named(text: &str, prs: &[Target], repos: &BTreeSet<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("https://") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let end = from.find(|c: char| !(c.is_ascii_alphanumeric() || "-._~:/#".contains(c)));
        let (url, after) = from.split_at(end.unwrap_or(from.len()));
        // A full stop or colon after it belongs to the sentence.
        let bare = url.trim_end_matches(['.', ':', '/']);
        let plain =
            !out.ends_with(['(', '[', '"', '`']) && out.matches('`').count().is_multiple_of(2);
        let Some(p) = prs.iter().find(|p| plain && p.url == bare) else {
            out.push_str(url);
            rest = after;
            continue;
        };
        let bracketed = out.ends_with('<') && after.starts_with('>');
        if bracketed {
            out.pop();
        }
        out.push_str(&link(&label(p, repos), &p.url));
        out.push_str(&url[bare.len()..]);
        rest = &after[usize::from(bracketed)..];
    }
    out + rest
}

/// How many columns of `text` are the addresses of links, which nobody sees, and how many links.
#[must_use]
pub fn unseen(text: &str) -> (usize, usize) {
    let links = text.split("](").skip(1).filter_map(|s| s.split_once(')'));
    links.fold((0, 0), |(columns, n), (url, _)| {
        (columns + url.len() + 4, n + 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{Ask, Data};

    fn prs(of: &[(u32, &str)]) -> Vec<Target> {
        let items = of.iter().map(|(n, title)| {
            serde_json::json!({"taskId": "t_1", "ref": format!("https://github.com/o/r/pull/{n}"),
                "title": title, "createdAt": "2026-12-25"})
        });
        let listed = serde_json::json!({"items": items.collect::<Vec<_>>()});
        crate::views::captain::mention::prs(&listed, &Data::default())
    }

    #[test]
    fn a_known_address_gets_its_title() {
        let prs = prs(&[(1, "Kits"), (11, "[wip] Hours")]);
        let url = "https://github.com/o/r/pull/1";
        let kits = "[#1 Kits](https://github.com/o/r/pull/1)";
        for (text, want) in [
            (format!("合并 {url} 吗？"), format!("合并 {kits} 吗？")),
            (format!("{url}、{url}."), format!("{kits}、{kits}.")),
            (format!("<{url}>"), kits.to_owned()),
            (
                format!("{url}1"),
                "[#11 \\[wip\\] Hours](https://github.com/o/r/pull/11)".to_owned(),
            ),
        ] {
            assert_eq!(named(&text, &prs, &BTreeSet::new()), want);
        }
        for same in [
            format!("[mine]({url})"),
            format!("`gh pr view {url}`"),
            format!("{url}2"),
            format!("{url}/files"),
            "https://github.com/o/other/pull/1".to_owned(),
        ] {
            assert_eq!(named(&same, &prs, &BTreeSet::new()), same);
        }
    }

    #[test]
    fn prs_of_several_repositories_say_which() {
        let items = ["acme/bits", "acme/desk", "zoe/desk"].map(|repo| {
            serde_json::json!({"taskId": "t_1", "ref": format!("https://github.com/{repo}/pull/1"),
                "title": "Kits", "createdAt": "2026-12-27"})
        });
        let listed = serde_json::json!({"items": items});
        let prs = crate::views::captain::mention::prs(&listed, &Data::default());
        let labels = |repos: &[&str]| {
            let repos = repos
                .iter()
                .map(|r| format!("https://github.com/{r}/pull/1"));
            let text = repos.collect::<Vec<_>>().join("\n");
            let repos = repos_in(&text).collect();
            let named = named(&text, &prs, &repos);
            let label = |l: &str| l.split_once("](").unwrap().0[1..].to_owned();
            named.lines().map(label).collect::<Vec<_>>()
        };
        assert_eq!(labels(&["acme/bits"]), ["#1 Kits"]);
        assert_eq!(
            labels(&["acme/bits", "acme/desk"]),
            ["bits#1 Kits", "desk#1 Kits"]
        );
        assert_eq!(
            labels(&["acme/bits", "acme/desk", "zoe/desk"]),
            ["bits#1 Kits", "acme/desk#1 Kits", "zoe/desk#1 Kits"]
        );
    }

    #[test]
    fn a_list_of_prs_is_not_cut() {
        use super::super::choices::read;
        let prs = prs(&[1, 2, 3, 4, 5].map(|n| (n, "desk: add what the shop needs to know")));
        let urls: Vec<&str> = prs.iter().map(|p| p.url.as_str()).collect();
        let text = format!("按这个顺序合并这 5 个 PR 吗？\n{}", urls.join(" 、"));
        let mut c = Card {
            asked: read(&text),
            ..crate::views::asks::card::card(&Data::default(), &Ask::default())
        };
        assert!(wants(&c));
        name(&mut c, &prs);
        let asked = c.asked.unwrap();
        let (_, notes, cut) = asked.folded();
        assert!(!cut && notes.contains("[#5 desk"), "{notes}");
    }
}
