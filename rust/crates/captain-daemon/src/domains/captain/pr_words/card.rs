//! What the person's click or answer on a card orders for one PR.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::beside::{asks_without_kept_back, without_kept_back};
use super::either_or::chosen;
use super::except::without_left_out;
use super::given::is_given_to;
use super::ranges::in_full;
use super::said_yes::their_yes;
use super::several::{answered, is_list, is_named, names_only_this_or_its};
use super::solve::without_solving;
use super::these::{asks_for_these, without_their_yes};
use super::waits_for::without_the_wait;
use super::{Action, NOT, find_text, is_plain, matches, regex, replaced, shown, spaced, urls};

/// What closing means anyway, beside no PR of its own: "不合并 #21" and "关闭 #20，#21 先不合并" are about
/// that one (exploratory TQ157, 12/28).
pub(super) static UNMERGED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(?:(?:^|[，,、（(])\s*而?(?:都|先)?不(?:要|再|用)?合(?:并|进去)?|[,(]?\s*\bwithout merging(?: (?:it|them))?)[）)]?\s*([？?。，,\n]|吗|$)",
    )
});

const UNCLEAR: &str = "their answer to the card does not plainly say so";

/// Why the person's `answer` to the card `question` is no order to do `action` on the PR at `url`.
#[must_use]
pub fn card_refusal(
    question: &str,
    answer: &str,
    action: Action,
    url: &str,
    text: Option<&str>,
) -> Option<String> {
    // "关闭 #20 和 #21，不合并？" asks for no merge (real Claude, 12/28).
    let plainly = |t: &str| match action {
        Action::Close => replaced(&UNMERGED, t, " $1"),
        _ => t.to_owned(),
    };
    let (question, answer) = (&*plainly(question), &*plainly(answer));
    let about = match text {
        Some(text) => match around_text(question, text) {
            Some(about) => about,
            None => return Some("the card they answered does not show this text".to_owned()),
        },
        None => question.to_owned(),
    };
    // "Marco 点头后合并 #1 和 #2": that Marco agreed is looked at beside this (`click_waits`).
    let waited =
        (text.is_none() && action == Action::Merge).then(|| without_the_wait(question, answer));
    let waited = waited.flatten();
    let (question, answer) = match &waited {
        Some((question, answer)) => (question.as_str(), answer.as_str()),
        None => (question, answer),
    };
    let one_of_two = text.is_none().then(|| chosen(question, answer, action));
    let one_of_two = one_of_two.flatten();
    let question = one_of_two.as_deref().unwrap_or(question);
    let merges = text.is_none() && action == Action::Merge;
    let told = merges
        .then(|| without_their_yes(question, answer))
        .flatten();
    let who = told.as_ref().map(|(who, _)| who.as_str());
    let answer = told.as_ref().map_or(answer, |(_, rest)| rest.as_str());
    let one_kept = text
        .is_none()
        .then(|| asks_without_kept_back(question, action, url));
    let one_kept = one_kept.flatten();
    let question = one_kept.as_deref().unwrap_or(question);
    let of_it = is_card_of(&about, url)
        || (text.is_none() && is_named(question, url) && is_list(question, action))
        || (merges && asks_for_these(question, answer, who, url));
    if !of_it {
        return Some(
            "the card they answered names other PRs, and does not say how many it is for"
                .to_owned(),
        );
    }
    let answer = &in_full(answer, &urls(question));
    let Some(answer) = &without_left_out(answer, url) else {
        return Some("their answer to the card leaves this PR out, or may do so".to_owned());
    };
    let answer = without_kept_back(&without_solving(answer, action), action, url);
    let Some(answer) = answered(question, &answer) else {
        return Some(UNCLEAR.to_owned());
    };
    // Quoll's own button: "Ines 已同意，合并 #1" (real Claude, 12/25).
    let answer = match their_yes(&answer) {
        Some((_, rest)) if action == Action::Merge => rest,
        _ => answer,
    };
    let plain = action.asked_for(&answer) && is_plain(&answer, action);
    let this = names_only_this_or_its(question, &answer, url) && is_given_to(&answer, action, url);
    (!plain || !this).then(|| UNCLEAR.to_owned())
}

/// What the card `question` says around `text`; `None` when it does not show it word for word. What
/// a comment itself names is not what the card is about.
pub(super) fn around_text(question: &str, text: &str) -> Option<String> {
    let found = |card: &String| Some(card.replacen(find_text(card, text)?, " ", 1));
    shown(question).iter().find_map(found)
}

/// Whether the person clicked the one choice of the card `question` that posts `text` on the PR at
/// `url`: it shows the text, and every other choice says no. Quoll words these buttons itself, and
/// "就这样发" and "发表评论" were refused after the click (real Claude, 12/25): no list of words keeps
/// up with that.
#[must_use]
pub fn is_the_yes(question: &str, options: &[String], answer: &str, url: &str, text: &str) -> bool {
    let Some(about) = around_text(question, text).filter(|a| is_card_of(a, url)) else {
        return false;
    };
    let answer = answer.trim();
    let (no, yes): (Vec<&str>, Vec<&str>) =
        (options.iter().map(|o| o.trim())).partition(|o| matches(&NOT, o));
    let offers = |t: &str| Action::Comment.asked_for(&spaced(t));
    !no.is_empty() && yes == [answer] && (offers(&about) || offers(answer))
}

/// Whether the card `question` is about the PR at `url` and no other.
#[must_use]
pub fn is_card_of(question: &str, url: &str) -> bool {
    urls(question) == BTreeSet::from([url.to_owned()])
}

/// Whether one of the choices of `card` is an order that `captain pr` would carry out for the PR at `url`.
#[must_use]
pub fn offers_to_do(card: &str, options: &[String], url: &str) -> bool {
    let orders = |option: &String| {
        [Action::Merge, Action::Approve, Action::Close]
            .into_iter()
            .any(|a| card_refusal(card, option, a, url, None).is_none())
    };
    options.iter().any(orders)
}
