//! Which PR an order in the chat is about, when it does not give the address.

use std::collections::BTreeSet;

use super::all_told::is_told_of;
use super::given::is_given_to;
use super::held::is_held;
use super::in_order::is_of_the_asked;
use super::several::{HowMany, is_among, is_of_the_rest};
use super::told_of_one::named_in_turn;
use super::{
    Action, BARE, NO_MERGE, NUMBER, Said, URL, all, quoted, spaced, theirs, urls, without,
};

/// How `own` names PRs without a URL: `#41`, `PR 41`, `acme/site#41`, or a bare `41` when that is
/// the number of a PR in the chat; failing that, any number.
pub(super) fn numbers(own: &str, in_chat: &BTreeSet<String>) -> Vec<(Option<String>, String)> {
    let named: Vec<_> = all(&NUMBER)
        .into_iter()
        .flat_map(|r| r.captures_iter(own))
        .map(|c| (c.get(1).map(|m| m.as_str().to_owned()), c[2].to_owned()))
        .collect();
    if !named.is_empty() {
        return named;
    }
    let bare: Vec<String> = all(&BARE)
        .into_iter()
        .flat_map(|r| r.find_iter(own))
        .map(|m| m.as_str().to_owned())
        .collect();
    let of_pr = |n: &&String| in_chat.iter().any(|u| u.ends_with(&format!("/{n}")));
    let known: Vec<String> = bare.iter().filter(of_pr).cloned().collect();
    let found = if known.is_empty() { bare } else { known };
    found.into_iter().map(|n| (None, n)).collect()
}

/// What is open there says which PR is meant only when they named the repository.
fn open_there(said: &Said<'_>, repo_named: bool) -> BTreeSet<String> {
    if repo_named {
        said.open.clone()
    } else {
        BTreeSet::new()
    }
}

/// Why it is not clear that `own`, the words of `said` without quotes and the text, is about the PR
/// at `url`. `repo_named`: they named its repository, so the PRs of others are not in question.
/// `how_many`: the order is for several.
pub(super) fn which(
    said: &Said<'_>,
    own: &str,
    (repo_named, how_many): (bool, Option<HowMany>),
    action: Action,
    url: &str,
) -> Option<String> {
    const OTHER: &str = "the person named another PR";
    let (repo, number) = all(&URL)
        .and_then(|r| r.captures(url))
        .map(|c| (c[1].to_owned(), c[2].to_owned()))?;
    let mut own = spaced(own);
    if action == Action::Approve {
        own = without(&NO_MERGE, &own);
    }
    let mixed_up = || {
        (!is_given_to(&own, action, url)).then(|| {
            "they name several PRs or orders, and not plainly this one for this".to_owned()
        })
    };
    let named = urls(&own);
    if !named.is_empty() {
        if !named.contains(url) {
            return Some(OTHER.to_owned());
        }
        return mixed_up();
    }
    let in_repo = |prs: &mut BTreeSet<String>| {
        prs.retain(|u| !repo_named || u.starts_with(&format!("https://{repo}/pull/")));
    };
    let in_question = |t: &str| {
        let mut prs = urls(t);
        in_repo(&mut prs);
        prs
    };
    let open = open_there(said, repo_named);
    if how_many.is_some_and(|how| is_held(how, said, url)) {
        return Some("the person held this PR up before".to_owned());
    }
    if let Some(HowMany::Rest(count)) = how_many {
        let named = said.before.iter().flat_map(|t| in_question(t)).collect();
        let these = quoted(said.words).is_none() && is_of_the_rest(count, &named, said, url);
        return (!these).then(|| {
            "it is not clear which PRs are left: not every open one named in the chat is Quoll's own, or this is not one of them, or their number differs".to_owned()
        });
    }
    if let Some(HowMany::Count(n)) = how_many
        && action == Action::Merge
        && let Some(these) = is_of_the_asked(n, said, url)
    {
        return (!these).then(|| OTHER.to_owned());
    }
    if let Some(how) = how_many {
        let mut chat = match (quoted(said.words), how) {
            (Some(q), _) => vec![urls(&q)],
            (None, HowMany::All) => named_in_turn(said),
            (None, _) => said.before.iter().rev().map(|t| urls(t)).collect(),
        };
        chat.iter_mut().for_each(in_repo);
        let apart = theirs::apart_from(said, action, url);
        let these = is_among(how, chat.into_iter(), &open, &apart, url)
            || is_told_of(how, said, action, url);
        return (!these).then(|| theirs::unclear(&apart).to_owned());
    }
    let in_chat: BTreeSet<String> = said.before.iter().flat_map(|t| in_question(t)).collect();
    let numbers = numbers(&own, &in_chat);
    let this = |(r, n): &(Option<String>, String)| {
        *n == number && r.as_ref().is_none_or(|r| repo.ends_with(&format!("/{r}")))
    };
    if numbers.iter().any(this) {
        let mut same = in_chat
            .iter()
            .filter(|u| u.ends_with(&format!("/{number}")));
        if same.clone().any(|u| u != url) {
            return Some("the chat has several PRs with this number".to_owned());
        }
        // Their own new PR, not named with its address yet: they give its number, and every
        // PR here is of one repository. In a new chat Quoll has opened none, and what its sources see
        // says so.
        let here = format!("https://{repo}/pull/");
        let only_repo = said.open.contains(url)
            && self::numbers(said.words, &said.open).iter().any(this)
            && (said.alone || !said.own.is_empty())
            && (said.own.iter().chain(&in_chat)).all(|u| u.starts_with(&here));
        let known = same.next().is_some() || open.contains(url) || only_repo;
        if !known && action == Action::Merge {
            return Some("the chat does not show which repository's PR this is".to_owned());
        }
        return mixed_up();
    }
    if !numbers.is_empty() {
        return Some(OTHER.to_owned());
    }
    // "approve it": the PR in what they quote, else the one spoken of last, when it is one alone.
    let last = quoted(said.words).map_or_else(
        || {
            let mut chat = said.before.iter().rev().map(|t| in_question(t));
            chat.find(|u| !u.is_empty()).unwrap_or_default()
        },
        |q| in_question(&q),
    );
    let this = BTreeSet::from([url.to_owned()]);
    (last != this && open != this).then(|| {
        let why = "it is not clear which PR the person means";
        if last.is_empty() {
            format!("{why}: the chat named none before")
        } else {
            format!("{why}: the PRs named last in the chat are not this one alone")
        }
    })
}
