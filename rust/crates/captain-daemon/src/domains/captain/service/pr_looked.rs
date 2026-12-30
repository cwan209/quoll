//! What the small model of `pr_second_look.rs` is asked about, and its last answer. Asked about every open PR
//! it wrote a line for each, and after a long day nearly each had been spoken of: 11 s with 25 of them (real
//! Claude, 12/30). So it gets the ones that wait for its answer, and those the newest words may be about.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::pr_second_look::{Line, Say, Verdict, name_of};
use crate::domains::captain::pr_words::{is_named, names};

/// So many of the person's newest messages say what may be asked next.
const NEWEST: usize = 3;
/// "这五个都合了吧" is about what Quoll had just listed. A list of all that is open is too long to ask about.
const LISTED: usize = 8;

/// The last answer, and the person's words it was for: five PRs of one sentence are one question, and
/// asking again until the answer is yes gets nowhere. With what was open then: "49 前面的都合完了就把它也合了" was a
/// "no" still, 8 s after the last of those was merged (real Claude, 12/29).
#[derive(Debug, Default)]
pub(super) struct Looked {
    last: Mutex<Option<(String, Answer)>>,
    /// The PRs of the orders that are on their way, each with how many.
    waiting: Mutex<BTreeMap<String, usize>>,
}

#[derive(Debug)]
pub(super) struct Answer {
    pub open: BTreeSet<String>,
    pub about: BTreeSet<String>,
    pub all: Vec<Verdict>,
}

/// An order on its way; over when it is dropped.
#[derive(Debug)]
pub(super) struct OnItsWay<'a>(&'a Looked, String);

impl Drop for OnItsWay<'_> {
    fn drop(&mut self) {
        let mut waiting = locked(&self.0.waiting);
        if let Some(n) = waiting.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                waiting.remove(&self.1);
            }
        }
    }
}

/// Whether the number of the PR at `url` stands in `text`, with or without a `#`. A count taken for one only
/// makes the answer a line longer.
fn has_number(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next();
    text.split(|c: char| !c.is_ascii_digit())
        .any(|n| Some(n) == number)
}

/// The PRs of `known` in what Quoll wrote right before the newest words of the person.
fn just_told<'a>(chat: &[Line], known: &'a BTreeSet<String>) -> Vec<&'a String> {
    let before = chat.iter().rev().skip_while(|l| l.source.is_none()).skip(1);
    let told: Vec<&Line> = before.take_while(|l| l.source.is_none()).collect();
    let is_told = |u: &&String| told.iter().any(|l| is_named(&l.text, u));
    let all: Vec<&String> = known.iter().filter(is_told).collect();
    if all.len() > LISTED { Vec::new() } else { all }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Looked {
    /// An order for the PR at `url` comes: they are carried out one after another, and one reading does for all.
    /// Claude Code runs the commands of one answer in turn, so mostly just one is on its way.
    pub fn comes(&self, url: &str) -> OnItsWay<'_> {
        *locked(&self.waiting).entry(url.to_owned()).or_default() += 1;
        OnItsWay(self, url.to_owned())
    }

    /// The names of the PRs to ask about, with the one at `url`. `known`: those that are open.
    pub fn about(&self, url: &str, chat: &[Line], known: &BTreeSet<String>) -> BTreeSet<String> {
        let newest = chat.iter().rev().filter(|l| l.source.is_some());
        let newest: Vec<&Line> = newest.take(NEWEST).collect();
        let waiting: Vec<String> = locked(&self.waiting).keys().cloned().collect();
        let told = just_told(chat, known);
        let is_meant = |u: &&String| {
            waiting.contains(u)
                || told.contains(u)
                || (newest.iter()).any(|l| names(&l.text, u, known) || has_number(&l.text, u))
        };
        let open = known.iter().filter(is_meant).map(String::as_str);
        open.chain([url]).map(name_of).collect()
    }

    pub fn at(&self, words: &str, name: &str, open: &BTreeSet<String>) -> Option<Verdict> {
        let kept = locked(&self.last);
        let (_, kept) = kept.as_ref().filter(|(w, _)| w == words)?;
        if !kept.about.contains(name) {
            return None;
        }
        // One that it was asked about and left out.
        let left_out = || Verdict {
            pr: name.to_owned(),
            say: Say::No,
            quote: String::new(),
            came: String::new(),
            why: "left out of the answer".to_owned(),
        };
        let found = kept.all.iter().find(|v| v.pr == name).cloned();
        let found = found.unwrap_or_else(left_out);
        (found.say != Say::No || kept.open == *open).then_some(found)
    }

    pub fn keep(&self, words: String, answer: Answer) {
        *locked(&self.last) = Some((words, answer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(n: u8) -> String {
        format!("https://github.com/acme/site/pull/{n}")
    }

    fn name(n: u8) -> String {
        format!("acme/site#{n}")
    }

    #[test]
    fn one_answer_serves_every_pr_of_the_same_words() {
        let looked = Looked::default();
        let of = |n: u8, say| Verdict {
            pr: name(n),
            say,
            quote: String::new(),
            came: String::new(),
            why: String::new(),
        };
        let open: BTreeSet<String> = [url(41), url(42), url(43), url(44)].into();
        let answer = Answer {
            open: open.clone(),
            about: [name(41), name(42), name(43)].into(),
            all: vec![of(41, Say::Merge), of(42, Say::No)],
        };
        looked.keep("1 2".into(), answer);
        let say = |words: &str, n: u8| looked.at(words, &name(n), &open).map(|v| v.say);
        assert_eq!(say("1 2", 42), Some(Say::No));
        // Asked about and left out is a "no"; not asked about is no answer.
        assert_eq!(say("1 2", 43), Some(Say::No));
        assert_eq!(say("1 2", 44), None);
        assert_eq!(say("1 2 3", 41), None);
        // What it waited for may have been merged; a yes stays one.
        let fewer = [url(42)].into();
        assert!(looked.at("1 2", &name(42), &fewer).is_none());
        assert!(looked.at("1 2", &name(43), &fewer).is_none());
        assert!(looked.at("1 2", &name(41), &fewer).is_some());
    }

    #[test]
    fn it_is_asked_about_what_waits_and_what_they_just_spoke_of() {
        let looked = Looked::default();
        let known: BTreeSet<String> = (30..=50).map(url).collect();
        let line = |who: &str, text: &str| Line {
            source: (who == "p").then(|| "m".to_owned()),
            at: "2026-12-30T10:00:00Z".into(),
            text: text.to_owned(),
        };
        let chat = [
            line("p", "30 31 都合了吧"),
            line("q", "#32 还没合"),
            line("p", "珠子店的 41 42 都合了吧"),
            line("p", "先别合"),
            line("p", "只有 43，别的照旧"),
        ];
        let about = |u: u8| looked.about(&url(u), &chat, &known);
        let now: BTreeSet<String> = [name(41), name(42), name(50)].into();
        assert!(about(50).is_superset(&now) && !about(50).contains(&name(30)));
        let on_its_way = (looked.comes(&url(49)), looked.comes(&url(49)));
        assert!(about(50).contains(&name(49)) && !about(50).contains(&name(32)));
        drop(on_its_way.0);
        assert!(about(50).contains(&name(49)));
        drop(on_its_way.1);
        assert!(!about(50).contains(&name(49)));
        // Five orders of one sentence were read five times, 7 s each (real Claude, 12/30).
        let of = |chat: &[Line]| looked.about(&url(41), chat, &known);
        let three: BTreeSet<String> = [name(41), name(42), name(43)].into();
        assert_eq!(of(&[line("p", "夜校 41 42 43 都合了吧")]), three);
        let row = |n: u8| format!("[#{n}]({})\n", url(n));
        let list = |n: std::ops::Range<u8>| n.map(row).collect::<Vec<_>>().concat();
        let these = [
            line("p", "还有哪些"),
            line("q", &format!("这三个现在都能合：\n{}", list(41..44))),
            line("p", "这三个都合了吧"),
            line("q", &format!("已合并 {}", list(44..45))),
        ];
        assert_eq!(of(&these), three);
        let long = [line("q", &list(30..50)), line("p", "都合了吧")];
        assert_eq!(of(&long), [name(41)].into());
    }
}
