//! What the patterns of `pr_words` do not know, a small model reads (Luke 12/27, on a card: "句式认不出时，
//! 小模型复核"). In seven days with real Claude about half of all orders in new words cost a card,
//! however many words were added. It sees the open PRs and the chat, and says which ones the person
//! ordered. It only ever turns a "no" into a yes, and only where [`stands`] finds the person's own
//! words for it: an outright "not yet" is no matter for a model.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::LazyLock;
use std::time::Duration;

use captain_core::{Ask, CaptainMessage};
use captain_protocol::{CaptainError, ErrorCode};
use regex::Regex;
use serde::Deserialize;

use super::Captain;
use super::pr::{FRESH_MS, Given, PrOrder, gh, invalid, is_used, row_of, spoken};
use super::pr_as_told::Change;
use super::pr_changed::standing;
use super::pr_goes_on::{in_an_answer, is_of_an_old_order, lets_go_on, takes_a_choice};
use super::pr_green::since;
use super::pr_looked::Answer;
use super::pr_mended::wish;
use super::pr_solved::says_nothing;
use super::pr_stacked::merged_below;
use super::pr_told::told_rows;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, holds_another_number, holds_by_name, holds_only_others, is_for_each_asked, is_named,
    is_of_others, is_placed_here, is_plain_hold, lets_number_go, may_mean_it, names,
    promises_to_solve, says_to_solve, sets_a_wait, speaks_of, unlike_items, urls, with_sharp,
    without_others,
};
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::lessons::asking::{Asked, ask, json};
use crate::domains::sources::pr_checks::{all_open, sees_only};
use crate::domains::text::clip;

/// So many of the newest lines of the chat are shown to it, and so many older ones of the person that name
/// an open PR: "#64 等 Petra 定下来就可以进" was 11 minutes and more than 40 lines old (real Claude, 12/27).
/// "Carla 来过电话，两篇她都挑不出毛病" names none and ends such a wait, so of the older ones without a name
/// some are shown as well (real Claude, 12/28).
const LINES: usize = 40;
const OLDER: usize = 15;
const UNNAMED: usize = 25;
const LONGEST: usize = 800;
/// Quoll waits for the answer, which takes 3 to 6 s, and on a busy computer 25 and more: given up then, it
/// cost a card (real Claude, 12/28).
const WITHIN: Duration = Duration::from_secs(60);
const MAX_COST_USD: f64 = 0.1;
/// Shorter words are a yes only as the whole message: "要" is in half of all sentences.
const SHORT: usize = 4;
pub(super) const CLAUSE_ENDS: [char; 13] = [
    '。', '，', '、', '；', '！', '？', ',', '.', ';', '!', '?', ':', '\n',
];

const SYSTEM: &str = "You check whether a person ordered a merge. You answer with JSON only.";
/// On 419 made-up chats (12/27), 65 of them written after the prompt: haiku read 8 as an order that were
/// none, this one 0, and it missed 3 that were. It takes the same 4 s and costs a cent.
pub(super) const MODEL: &str = "sonnet";
/// Measure a change of it: `judge_eval.py` in the project's files, `merge-words/model`.
const RULES: &str = include_str!("pr_second_look.md");

/// One line of the chat, or a card with its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// The message or the card; `None` where Quoll speaks.
    pub source: Option<String>,
    pub at: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Say {
    Merge,
    AfterChecks,
    No,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct Verdict {
    pub pr: String,
    pub say: Say,
    #[serde(default)]
    pub quote: String,
    /// What ends a wait.
    #[serde(default)]
    pub came: String,
    #[serde(default)]
    pub why: String,
}

#[derive(Deserialize)]
struct Read {
    prs: Vec<Verdict>,
}

/// `text` as two copies of it are compared: a model writes "全都放行,撞上的…" where they typed "，" (12/30).
pub(super) fn bare(text: &str) -> String {
    const WIDE: [char; 6] = ['，', '。', '！', '？', '；', '：'];
    let half = |c: char| WIDE.iter().position(|w| *w == c);
    let plain = |c: char| half(c).and_then(|i| ",.!?;:".chars().nth(i)).unwrap_or(c);
    let kept = text.chars().filter(|c| !c.is_whitespace());
    kept.map(plain).collect()
}

fn number_of(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or_default()
}

/// `acme/site#41`.
pub(super) fn name_of(url: &str) -> String {
    format!("{}#{}", repo_of(url).unwrap_or_default(), number_of(url))
}

/// What the person and Quoll said, oldest first. The row of a click has only a piece of its question:
/// the card is there instead.
pub(super) fn lines(items: &[CaptainMessage], cards: &[Ask]) -> Vec<Line> {
    let rows = told_rows(items, items.len()).into_iter();
    let rows = rows.filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))));
    let mut all: Vec<Line> = rows
        .map(|m| Line {
            source: spoken(m, items).then(|| m.id.clone()),
            at: m.created_at.clone(),
            text: m.body.clone(),
        })
        .collect();
    let first = all.first().map_or(String::new(), |l| l.at.clone());
    for a in cards
        .iter()
        .filter(|a| a.closed_by.as_deref() == Some("user"))
    {
        let (Some(answer), Some(at)) = (&a.answer, &a.answered_at) else {
            continue;
        };
        if *at < first {
            continue;
        }
        for (source, text) in [(None, &a.body), (Some(a.id.clone()), answer)] {
            all.push(Line {
                source,
                at: at.clone(),
                text: text.clone(),
            });
        }
    }
    // Stable: a question stays before its answer.
    all.sort_by(|a, b| a.at.cmp(&b.at));
    all
}

/// What the model gets to see of the `chat`.
fn shown<'a>(chat: &'a [Line], prs: &[Open]) -> Vec<&'a Line> {
    let known: BTreeSet<String> = prs.iter().map(|p| p.url.clone()).collect();
    let about =
        |l: &&Line| l.source.is_some() && prs.iter().any(|p| names(&l.text, &p.url, &known));
    let (old, new) = chat.split_at(chat.len().saturating_sub(LINES));
    let named = old.iter().filter(about).count().saturating_sub(OLDER);
    // One about a PR that is closed says nothing of these.
    let theirs = |l: &&Line| l.source.is_some() && (about(l) || !l.text.contains('#'));
    let rest = old.iter().filter(theirs).filter(|l| !about(l)).count();
    let (mut named, mut rest) = (named, rest.saturating_sub(UNNAMED));
    let mut seen: Vec<&Line> = Vec::new();
    for l in old.iter().filter(theirs) {
        let skip = if about(&l) { &mut named } else { &mut rest };
        if *skip > 0 {
            *skip -= 1;
        } else {
            seen.push(l);
        }
    }
    seen.extend(new);
    seen
}

/// An open PR as the model sees it.
pub(super) struct Open {
    pub url: String,
    title: String,
    by: String,
    /// The PR it is stacked on, "#52, which is merged"; empty for one that goes into the default branch.
    on: String,
}

impl Open {
    pub fn told(&self) -> String {
        let title = self.title.split_whitespace().collect::<Vec<_>>().join(" ");
        let on = match self.on.as_str() {
            "" => String::new(),
            on => format!(", stands on {on}"),
        };
        format!("{} {title} (opened by {}{on})", name_of(&self.url), self.by)
    }
}

fn prompt(
    prs: &[Open],
    chat: &[Line],
    change: Option<(&str, &Change)>,
    about: &BTreeSet<String>,
) -> String {
    let mut out = format!("{RULES}\n# Open PRs\n");
    for p in prs {
        let _ = writeln!(out, "- {}", p.told());
    }
    out.push_str("\n# The chat\n");
    for l in shown(chat, prs) {
        let who = if l.source.is_some() {
            "PERSON"
        } else {
            "QUOLL"
        };
        // A new line that begins with "PERSON:" is none of theirs.
        let text = clip(l.text.trim(), LONGEST).replace('\n', "\n  ");
        let _ = writeln!(out, "{who}: {text}");
    }
    if let Some((url, change)) = change {
        let _ = writeln!(out, "\n# What changed in {} since", name_of(url));
        out.push_str(&change.text);
    }
    let about: Vec<&str> = about.iter().map(String::as_str).collect();
    let _ = writeln!(out, "\n# Asked about\n{}", about.join(", "));
    out
}

/// The line of the person that has `quote`, the newest one.
fn quoted<'a>(chat: &'a [Line], quote: &str) -> Option<(usize, &'a Line)> {
    let quote = bare(quote);
    if quote.is_empty() {
        return None;
    }
    let mine = || (chat.iter().enumerate().rev()).filter(|(_, l)| l.source.is_some());
    let whole = mine().find(|(_, l)| bare(&l.text) == quote);
    let long = quote.chars().count() >= SHORT;
    // "43 进。本地珠子店加客户报错了 …": as short as that, it is an order when it stands by itself and has the
    // number in it (2 of 2 cost a card, real Claude, 12/28).
    let numbered = quote.contains(|c: char| c.is_ascii_digit());
    // "Rosa 说可以了，合吧": the model quotes the last two characters alone.
    let newest = mine().next().map(|(i, _)| i);
    let ends = quote.contains('合') && quote.chars().count() > 1;
    let ends_newest = mine().find(|(i, l)| {
        ends && Some(*i) == newest && l.text.split(CLAUSE_ENDS).any(|c| bare(c) == quote)
    });
    let says_it = |l: &Line| {
        long && bare(&l.text).contains(&quote)
            || numbered && l.text.split(CLAUSE_ENDS).any(|c| bare(c) == quote)
    };
    whole
        .or(ends_newest)
        .or_else(|| mine().find(|(_, l)| says_it(l)))
}

/// As [`quoted`], when the model put the place in front of what they wrote: "珠子店 365 也合了" for "365 也合了" (real
/// Claude, 12/30). Only what stands by itself.
fn quoted_with_place<'a>(chat: &'a [Line], quote: &str) -> Option<(usize, &'a Line)> {
    let at = quote.find(|c: char| c.is_ascii_digit() || c == '#')?;
    let (place, rest) = (quote.get(..at)?.trim(), bare(quote.get(at..)?));
    let is_place = (2..=8).contains(&place.chars().count())
        && (place.chars()).all(|c| !c.is_ascii() && !"别不未没先等合停勿".contains(c));
    let mine = || (chat.iter().enumerate().rev()).filter(|(_, l)| l.source.is_some());
    let found = mine().find(|(_, l)| l.text.split(CLAUSE_ENDS).any(|c| bare(c) == rest));
    found.filter(|_| is_place)
}

/// Whether so short a `quote` names the PR at `url` by its bare number; `None` when it has no number.
fn is_by_number(quote: &str, url: &str) -> Option<bool> {
    let this = url.rsplit('/').next().unwrap_or_default();
    let short = bare(quote).chars().count() < SHORT;
    let mut numbers = quote.split(|c: char| !c.is_ascii_digit());
    let first = numbers.find(|n| !n.is_empty()).filter(|_| short);
    first.map(|n| n == this)
}

/// What follows the number of things that are counted, and no PR.
const COUNTED: &str = "个条次分点天人年月日秒小行处件份%.:：/-号家位张种轮遍步组套项段句章节层楼题类倍周期页版篇台名块元米";

/// Whether `quote` begins with a list of places with their numbers, the PR at `url` among them: "珠子店 445 夜校
/// 452 合了吧" named a colleague's #445 for nobody, as the next place stood between it and the order (real
/// Claude, 12/30).
fn is_listed_with_its_place(quote: &str, url: &str) -> bool {
    static PLACES: LazyLock<Option<Regex>> = LazyLock::new(|| {
        let numbers = r"\d{1,7}(?:(?:\s*[、,，和跟与]\s*|\s+)\d{1,7})*";
        let place = format!(
            r"[\p{{Han}}&&[^别不未没先等合停勿除外共约到第过了好完改和跟与{}]]{{2,6}}的?\s*",
            regex::escape(COUNTED)
        );
        let one = format!("{place}{numbers}");
        Regex::new(&format!(r"^{one}(?:\s*[、,，和跟与]?\s*{one})+")).ok()
    });
    let quote = quote.trim_start();
    let Some(list) = PLACES.as_ref().and_then(|r| r.find(quote)) else {
        return false;
    };
    let after = quote[list.end()..].trim_start();
    let mut numbers = list.as_str().split(|c: char| !c.is_ascii_digit());
    !after.starts_with(|c| COUNTED.contains(c))
        && numbers.any(|n| url.rsplit('/').next() == Some(n))
}

/// Whether `quote`, an order as the model read it, begins with the bare number of the PR at `url`: "32 发货的人说
/// 可以了，合吧", "夜校的 77 我看过了，合". The model said to merge them, and a card asked all the same, three of three
/// (real Claude, 12/29). Not "32 个测试都过了，合吧": a count taken for a PR lifts its hold, so in doubt it is a count.
pub(super) fn is_led_by_number(quote: &str, url: &str) -> bool {
    // "3 tests pass, merge" counts too. "3 Petra 看过了" does not.
    const SAID_OF_IT: [&str; 9] = [
        "is", "was", "looks", "can", "may", "has", "got", "ok", "please",
    ];
    static LIST: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^\d{1,7}(?:(?:\s*[、,，和跟与]\s*|\s+(?:and\s+)?)\d{1,7})*").ok()
    });
    let quote = quote.trim_start();
    let at = quote.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    let (before, rest) = quote.split_at(at);
    // "165 168 绿了就合": what is said is said of each.
    let end = (LIST.as_ref().and_then(|r| r.find(rest))).map_or(0, |m| m.end());
    let (numbers, after) = rest.split_at(end);
    let mut numbers = numbers.split(|c: char| !c.is_ascii_digit());
    let place = before.trim_end();
    let of_place = place.is_empty() || place.ends_with('的') && place.chars().count() <= 8;
    let after = after.trim_start();
    let word = after.split(|c: char| !c.is_ascii_alphabetic()).next();
    let word = word.filter(|w| !w.is_empty());
    let counts = after.starts_with(|c| COUNTED.contains(c))
        || word.is_some_and(|w| {
            let is_name = w.starts_with(|c: char| c.is_ascii_uppercase()) && !w.starts_with("PR");
            !is_name && !SAID_OF_IT.contains(&w)
        });
    of_place && !counts && numbers.any(|n| url.rsplit('/').next() == Some(n))
}

/// Whether the card answered at `at` names PRs and leaves the one at `url` out, and the answer has not its number:
/// "合并 #1 到 #13" on a card that says that #2 is none of them (12/31, 9 of 9 readings merged #2).
fn is_left_out(chat: &[Line], at: usize, url: &str) -> bool {
    let (Some(card), Some(answer)) = (at.checked_sub(1).and_then(|i| chat.get(i)), chat.get(at))
    else {
        return false;
    };
    let mut numbers = answer.text.split(|c: char| !c.is_ascii_digit());
    card.source.is_none() && is_of_others(&card.text, url) && !numbers.any(|n| n == number_of(url))
}

/// The words of the person that `v` rests on, when nothing they said outright is against it. `own`:
/// Quoll opened the PR; another one they must have named, in these words or in the wait that they end:
/// "#61 等 Ines 看过再合", "Ines 过了，送进去" (real Claude, 12/27). So must words from before `words`, those
/// that Quoll goes by now: "都合了吧" was over once Quoll had merged what it was about. With them, when they
/// were said, or when the wait ended.
fn stands<'a>(
    chat: &'a [Line],
    v: &Verdict,
    (url, own, words): (&str, bool, &str),
    (known, seen): (&BTreeSet<String>, &[String]),
) -> Option<(&'a Line, &'a str)> {
    let by_number = is_by_number(&v.quote, url);
    let by_number = by_number.filter(|_| !takes_a_choice(chat, &v.quote, url, known));
    if v.say == Say::No || by_number == Some(false) {
        return None;
    }
    let (at, line) = quoted(chat, &v.quote)
        .or_else(|| in_an_answer(chat, &v.quote))
        .or_else(|| quoted_with_place(chat, &v.quote))?;
    if tells_and_asks(&line.text) {
        return None;
    }
    let by_sharp = unlike_items(
        known.iter().chain(seen).cloned(),
        chat.iter().map(|l| l.text.as_str()),
    );
    let of_this = |l: &Line| without_others(&l.text, url, &by_sharp);
    // "夜校 499 先别合", where no PR has that number, held up four PRs of two shops, each a card, though the model
    // had read it right (real Claude, 12/30).
    let mine = |l: &&Line| {
        l.source.is_some()
            && is_plain_hold(&with_sharp(&of_this(l), &by_sharp), url)
            && !holds_only_others(&l.text, url, &by_sharp)
            && (!holds_another_number(&l.text, url) || may_mean_it(&l.text, url))
    };
    let held_since = |at: usize| chat[at..].iter().any(|l| mine(&l));
    // The model may name the old order, and not the answer that lets it go on.
    let goes_on = if held_since(at) {
        lets_go_on(chat, at, url, known)
    } else {
        None
    };
    let (at, line) = goes_on.map_or((at, line), |i| (i, &chat[i]));
    let since = held_since(at);
    let asked = at.checked_sub(1).and_then(|i| chat.get(i));
    let asked = asked.filter(|q| q.source.is_none());
    // Asked with `capi captain say`, the turn may end with a line of its own below the question.
    let mut told = chat[..at].iter().rev().take_while(|l| l.source.is_none());
    let each = told.find(|l| l.text.contains(['?', '？']));
    let each = each.filter(|q| is_for_each_asked(&q.text, &line.text, url, known));
    let asked = asked.filter(|q| is_named(&q.text, url));
    // A card names each of its PRs. A list of what is open names none: "都合了吧" under one is no word
    // about a colleague's.
    let click = line.source.as_ref().is_some_and(|s| s.starts_with("a_"));
    let alone = |q: &&Line| known.iter().filter(|u| is_named(&q.text, u)).count() < 2;
    let asked = asked.filter(|q| click || alone(q)).or(each);
    if click && is_left_out(chat, at, url) {
        return None;
    }
    // "先别让 22 进，发货的人还没问" was not over with "发货的人说 22 可以，合吧": a hold may leave the `#` out,
    // and so may the word that lifts it (real Claude, 12/29).
    let bare_yes = lets_number_go(&line.text, url);
    let by_name = bare_yes || names(&line.text, url, known);
    let led = is_led_by_number(&v.quote, url) || is_listed_with_its_place(&v.quote, url);
    let named = by_number.is_some()
        || by_name
        || led
        || asked.is_some()
        || is_of_an_old_order(chat, at, url, known);
    // "#41 先别合" goes on until they name #41 again, or until the one it waits for has agreed: "#64 先别动，
    // Carla 还没看", "Carla 挑不出毛病，放它们过吧" (real Claude, 12/28).
    let ended = |i: usize| {
        let came = chat.get(i + 1..).and_then(|c| quoted(c, &v.came));
        let hold = &chat[i].text;
        came.is_some_and(|(_, c)| sets_a_wait(hold, url) || is_of_the_same(hold, &c.text))
    };
    let before = !named
        && (0..at).any(|i| {
            chat[i].source.is_some() && holds_by_name(&chat[i].text, url, known) && !ended(i)
        });
    // "Rosa 点头后合并 #41" is over once they wrote something that says so, not because a model thinks it.
    let wait = |l: &Line| l.source.is_some() && sets_a_wait(&of_this(l), url);
    // One of long ago that names no PR was about another.
    let recent = chat.len().saturating_sub(LINES);
    let set = (0..chat.len())
        .rev()
        .find(|i| wait(&chat[*i]) && (*i >= recent || names(&chat[*i].text, url, known)));
    let came = set.and_then(|w| Some(quoted(chat.get(w + 1..)?, &v.came)?.1));
    let over = set.is_none() || came.is_some();
    // So is one that they held up by its number, once that hold has ended: "#50 先别动，Petra 还没看".
    let held = (0..at).any(|i| {
        let t = &chat[i].text;
        chat[i].source.is_some()
            && holds_by_name(t, url, known)
            && (bare_yes || speaks_of(t, url, known) && ended(i))
    });
    let in_wait = held || set.is_some_and(|w| names(&chat[w].text, url, known));
    let now = |l: &Line| l.source.is_some() && bare(&l.text).contains(&bare(words));
    let older = chat.iter().rposition(now).is_some_and(|n| at < n);
    let enough = in_wait
        || if older {
            by_name || led || click && asked.is_some()
        } else {
            own || named
        };
    let when = came.map_or(line.at.as_str(), |c| c.at.as_str().max(&line.at));
    (!since && !before && over && enough).then_some((line, when))
}

/// "四个都合了，冲突你处理了吗" tells that they are merged and asks about it, though none is: read as an order four
/// times of five (12/31).
fn tells_and_asks(text: &str) -> bool {
    let text = text.trim_end();
    let asks = text.ends_with(['?', '？', '吗']);
    let is_told = |c: &str| c.ends_with("合了") || c.ends_with("合并了") || c.ends_with("合掉了");
    asks && text.split(CLAUSE_ENDS).any(|c| is_told(c.trim_end()))
}

/// Words that begin a sentence with a capital and are nobody's name: "Please don't merge #41 yet" was over
/// with "Please ship the rest" (exploratory TQ155, 12/28).
const NOBODY: [&str; 36] = [
    "please", "don", "the", "that", "this", "these", "those", "they", "them", "let", "not", "hold",
    "merge", "wait", "yes", "but", "and", "all", "its", "just", "also", "now", "then", "leave",
    "keep", "can", "you", "when", "once", "until", "after", "for", "okay", "pull", "quoll", "ship",
];

/// Whether a name stands in both, in Latin letters: "Carla 还没看" and "Carla 来过电话".
fn is_of_the_same(hold: &str, came: &str) -> bool {
    let names = |t: &str| -> BTreeSet<String> {
        let words = t.split(|c: char| !c.is_ascii_alphabetic());
        let begins = |w: &&str| w.len() > 2 && w.starts_with(|c: char| c.is_ascii_uppercase());
        let named = |w: &&str| !NOBODY.contains(&w.to_ascii_lowercase().as_str());
        (words.filter(begins).filter(named).map(str::to_owned)).collect()
    };
    !names(hold).is_disjoint(&names(came))
}

/// Whether "#5" in `text` may as well be the #5 of another repository.
pub(super) fn has_twin(text: &str, url: &str, open: &[&str]) -> bool {
    let number = |u: &str| u.rsplit('/').next().map(str::to_owned);
    let repo = repo_of(url).and_then(|r| r.rsplit('/').next());
    let says_where = repo.is_some_and(|r| text.contains(r));
    !says_where && open.iter().any(|o| *o != url && number(o) == number(url))
}

impl Captain {
    /// The order for `p` in the person's words, as a small model reads them; `no` when it finds none, or
    /// gives no answer.
    pub(super) async fn second_look(
        &self,
        p: &PrOrder,
        no: CaptainError,
    ) -> Result<Given, CaptainError> {
        let refused = no.body.code == ErrorCode::Forbidden;
        let reads = refused && self.rt.config.flag("CAPTAIN_MERGE_READER");
        if reads && matches!(p.action, Action::Close | Action::Comment) {
            let found = if p.action == Action::Close {
                self.told_to_close(p).await
            } else {
                self.told_to_comment(p).await
            };
            return match found {
                Ok(Some(given)) => Ok(given),
                Ok(None) | Err(_) => Err(no),
            };
        }
        if p.action != Action::Merge || !reads {
            return Err(no);
        }
        match self.read_anew(p, false).await {
            Ok(Some(given)) => Ok(given),
            Ok(None) => Err(no),
            Err(e) => {
                tracing::warn!(url = p.url, error = %e, "no model read the words for a merge");
                Err(no)
            }
        }
    }

    /// `settled`: that they mean this PR is settled, and only what they want with it is not.
    pub(super) async fn read_anew(
        &self,
        p: &PrOrder,
        settled: bool,
    ) -> Result<Option<Given>, CaptainError> {
        let ((items, cards), seen) = self.store.query(|c| Ok((since(c)?, all_open(c)?)))?;
        let chat = lines(&items, &cards);
        let words = bare(&p.words);
        let theirs = |l: &Line| l.source.is_some() && bare(&l.text).contains(&words);
        if words.is_empty() || !chat.iter().any(theirs) {
            return Ok(None);
        }
        // As in `judged`: elsewhere the name of a repository does not say whose it is. A card or a list
        // with the address of the PR does (real Claude, 12/27).
        let shown = chat.iter().any(|l| urls(&l.text).contains(&p.url));
        if !shown && !self.store.query(|c| sees_only(c, &p.url))? && !self.works_in(&p.url)? {
            return Ok(None);
        }
        let own: BTreeSet<String> = self.own_prs()?.into_iter().collect();
        let said: Vec<&str> = (chat.iter().filter(|l| l.source.is_some()))
            .map(|l| l.at.as_str())
            .collect();
        let mine = own.contains(&p.url);
        let change = self.changed_as_told(&p.url, &items, mine).await?;
        let head = change.as_ref().map_or("", |c| &c.head);
        let (key, name) = (format!("{} {head}", said.join(" ")), name_of(&p.url));
        let (open, prs) = self.open_now(&p.url, &own).await?;
        let known: BTreeSet<String> = open.keys().cloned().collect();
        let kept = self.looked.at(&key, &name, &known);
        let verdict = if let Some(v) = kept {
            v
        } else {
            let about = self.looked.about(&p.url, &chat, &known);
            let changed = change.as_ref().map(|c| (p.url.as_str(), c));
            let all = self.asked(prompt(&prs, &chat, changed, &about)).await?;
            let open = known.clone();
            self.looked.keep(key.clone(), Answer { open, about, all });
            let Some(v) = self.looked.at(&key, &name, &known) else {
                return Ok(None);
            };
            v
        };
        let line = stands(
            &chat,
            &verdict,
            (&p.url, settled || mine || change.is_some(), &p.words),
            (&known, &seen),
        );
        tracing::info!(url = p.url, say = ?verdict.say, why = verdict.why, quote = verdict.quote,
            came = verdict.came, stands = line.is_some(), "a model read the words for a merge");
        let Some((line, when, id)) = line.and_then(|(l, at)| Some((l, at, l.source.clone()?)))
        else {
            return Ok(None);
        };
        let at = ms_from_iso(&line.at).unwrap_or_default();
        // Wanted after the order, and not to be seen in the PR: no matter for a model.
        if change.is_none() && standing(&items, &p.url).is_some_and(|(wished, _)| wished >= at) {
            return Ok(None);
        }
        let others: Vec<&str> = prs.iter().map(|o| o.url.as_str()).collect();
        let placed = || is_placed_here(&line.text, chat.iter().map(|l| l.text.as_str()), &p.url);
        if is_used(&items, p, &id) || has_twin(&line.text, &p.url, &others) && !placed() {
            return Ok(None);
        }
        let now = self.rt.clock.now_ms();
        // One that waits for the checks was kept, and is as good as on the first day.
        let waits = self.merge_green.source_of_url(&p.url, now).as_ref() == Some(&id);
        // "#64 等 Petra" of this morning is as good as her yes of now.
        let newest = ms_from_iso(when).unwrap_or_default();
        if now - newest > FRESH_MS && !waits && change.is_none() {
            return Ok(None);
        }
        let titles = self.with_task_titles(&open)?;
        let checked = match &change {
            Some(c) => self.is_checked(&p.url, c)?,
            None => verdict.say == Say::AfterChecks,
        };
        let card = cards.iter().find(|a| a.id == id);
        Ok(Some(Given {
            wish: wish(&items, &id, &p.url, (&open, &titles)),
            solves: says_to_solve(&line.text) || card.is_some_and(|a| promises_to_solve(&a.body)),
            unsaid: says_nothing(Some(&line.text), card),
            condition: checked.then(|| line.text.clone()),
            as_told: change.map(|c| c.head),
            source: id,
            at,
        }))
    }

    /// What is open where the PR at `url` is, with their titles, and those of Quoll elsewhere.
    pub(super) async fn open_now(
        &self,
        url: &str,
        own: &BTreeSet<String>,
    ) -> Result<(BTreeMap<String, String>, Vec<Open>), CaptainError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Row {
            url: String,
            #[serde(default)]
            title: String,
            author: Option<Author>,
            #[serde(default)]
            base_ref_name: String,
            #[serde(default)]
            head_ref_name: String,
        }
        #[derive(Deserialize)]
        struct Author {
            login: String,
        }
        let repo = repo_of(url).ok_or_else(|| invalid("not a GitHub PR"))?;
        let args = ["pr", "list", "--repo", repo, "--state", "open"];
        let more = [
            "--json",
            "url,title,author,baseRefName,headRefName",
            "--limit",
            "60",
        ];
        let out = gh(&[&args[..], &more].concat()).await?;
        let rows: Vec<Row> = serde_json::from_str(&out.stdout).map_err(|_| {
            CaptainError::new(ErrorCode::Internal, "GitHub's answer could not be read")
        })?;
        let open: BTreeMap<String, String> =
            (rows.iter().map(|r| (r.url.clone(), r.title.clone()))).collect();
        let titles = self.with_task_titles(&open)?;
        // "53 前面的都合完了 就合 53" was a "no" while lower numbers were open: that #53 stood on #52 alone was
        // nowhere to be seen (real Claude, 12/29).
        let mut on = BTreeMap::new();
        for r in &rows {
            let below = (rows.iter()).find(|b| b.head_ref_name == r.base_ref_name);
            if let Some(b) = below.filter(|b| !b.head_ref_name.is_empty()) {
                on.insert(&r.url, format!("#{}, which is open", number_of(&b.url)));
            } else if r.url == url
                && let Some(b) = merged_below(url, &r.base_ref_name).await
            {
                on.insert(&r.url, format!("#{}, which is merged", number_of(&b)));
            }
        }
        let by = |u: &String| {
            let row = rows.iter().find(|r| r.url == *u);
            let login = row.and_then(|r| r.author.as_ref()).map(|a| a.login.clone());
            match login {
                _ if own.contains(u) => "Quoll".to_owned(),
                Some(login) => login,
                None => "somebody else".to_owned(),
            }
        };
        let prs = titles.iter().map(|(u, title)| Open {
            url: u.clone(),
            title: title.replace('\n', " / "),
            by: by(u),
            on: on.get(u).cloned().unwrap_or_default(),
        });
        let prs = prs.collect();
        Ok((open, prs))
    }

    async fn asked(&self, prompt: String) -> Result<Vec<Verdict>, CaptainError> {
        let failed = |why: &str| CaptainError::new(ErrorCode::Internal, why);
        let asked = Asked {
            system: SYSTEM,
            prompt,
            model: (self.rt.config.var("CAPTAIN_MERGE_READER_MODEL")).unwrap_or(MODEL),
            max_cost_usd: MAX_COST_USD,
            within: WITHIN,
        };
        let from = self.rt.clock.now_ms();
        let answer = Box::pin(ask(&self.rt, asked)).await;
        let ms = self.rt.clock.now_ms() - from;
        tracing::info!(
            ms,
            answered = answer.is_ok(),
            "a model was asked about a merge"
        );
        let answer = answer.map_err(|no| failed(&no.why))?;
        let read: Read = serde_json::from_str(json(&answer.text))
            .map_err(|_| failed("its answer cannot be read"))?;
        Ok(read.prs)
    }
}

#[cfg(test)]
#[path = "pr_second_look_tests.rs"]
mod tests;
