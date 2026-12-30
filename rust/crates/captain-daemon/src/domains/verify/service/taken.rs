//! The person said in the chat, or in answer to a worker's question, that work whose check did not
//! pass is taken as it is. Only the button of its card counted, so a second card asked for what they
//! had just said (real Claude, 12/30). The words are read here, never taken from an agent, and they
//! have to be plain: with one word more than known, the card stays.

use std::collections::HashSet;
use std::sync::LazyLock;

use captain_core::domains::verdicts::RecordVerdictParams;
use captain_core::{
    Ask, AskKind, AskListParams, AskState, Core, Task, TaskIntent, Verdict, VerdictResult,
    VerdictStage,
};
use captain_protocol::{CaptainError, Role};
use regex::Regex;

use crate::caller::Caller;
use crate::domains::captain::service::typed::typed_since;

fn regex(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

/// "Don't ask me again" holds nothing up.
static NO_MORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?:以后)?(?:别|不要|不用|不必|无需)再?(?:来)?(?:问|弹)(?:我)?(?:了)?|\b(?:don['’]?t|do not|no need to|stop) ask(?:ing)?(?: me)?(?: again)?\b",
    )
});
/// What holds back, asks back or sets a condition.
static HOLDS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)[?？不别没先再等但除或吗呢若]|如果|要是|可是|假如|还是|",
        r"n['’]t\b|\b(?:not|no|never|cannot|if|unless|but|until|till|wait|before|after|once|when|first|except|or|should|later|yet)\b",
    ))
});
/// Taking the work.
static TAKES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)收下|接受(?:这个|现在的|目前的)?(?:结果|现状)|[按算](?:它|作|作为)?(?:部分)?通过|",
        r"\b(?:accept|take) (?P<what>(?:[\w#]+ ){0,6}?)as (?:(?:it|they) )?(?:is|are|stands?|partial(?:ly passed)?|passed)\b|",
        r"\bcount (?:it|this|that) as (?:partially )?passed\b",
    ))
});
/// What may stand around that, without a meaning of its own.
static AROUND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)[那这]一?[张个项条]|[那这]样子?|现在|目前|现状|保持|维持|验收|直接|卡片|任务|今天|早上|上午|下午|昨天|刚才|",
        r"可以|就|按|照|算|行|好|吧|了|啊|的|它|卡|",
        r"\b(?:i|we|you|can|please|pls|thanks|thank|ok|okay|yes|just|keep|leave|it|this|that|the|card|task|one|as|is|and|then|will)\b|['’]ll\b",
    ))
});

fn without(r: &LazyLock<Option<Regex>>, text: &str) -> Option<String> {
    Some(r.as_ref()?.replace_all(text, " ").into_owned())
}

/// What `words` name besides taking the work as it is; `None` when they do not plainly say that.
fn names(words: &str) -> Option<String> {
    let text = without(&NO_MORE, words)?;
    if HOLDS.as_ref()?.is_match(&text) || !TAKES.as_ref()?.is_match(&text) {
        return None;
    }
    // "Accept the login page as it is": what they take is named inside.
    let named = TAKES.as_ref()?.replace_all(&text, " $what ").into_owned();
    without(&AROUND, &named)
}

/// The words in Latin letters or digits, and every other letter by itself.
fn pieces(text: &str) -> HashSet<String> {
    let mut all = HashSet::new();
    let mut word = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            all.insert(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            all.insert(c.to_string());
        }
    }
    if !word.is_empty() {
        all.insert(word);
    }
    all
}

/// Whether what is `named` is the task called `title`: it has every piece of it.
fn fits(named: &HashSet<String>, title: &str) -> bool {
    named.is_subset(&pieces(title))
}

/// Whether `words` take the work called `title`, where `others` could be meant as well.
fn takes(words: &str, title: &str, others: &[String]) -> bool {
    let Some(named) = names(words).map(|n| pieces(&n)) else {
        return false;
    };
    // One letter of a title is no name.
    let vague = named.len() == 1
        && named
            .iter()
            .all(|p| p.chars().count() == 1 && !p.is_ascii());
    !vague && fits(&named, title) && !others.iter().any(|o| fits(&named, o))
}

/// The task's last check, when it did not pass.
fn open_check(c: &Core, task_id: &str) -> Result<Option<Verdict>, CaptainError> {
    let last = c.verdict_list(task_id)?.into_iter().next();
    Ok(last.filter(|v| v.result != VerdictResult::Pass))
}

/// A pass that says so and keeps the findings, since only a passed task ships.
pub(super) fn pass(
    task_id: &str,
    run_id: Option<String>,
    last: Option<&Verdict>,
) -> RecordVerdictParams {
    let found = last.map_or("", |v| v.summary.as_str());
    RecordVerdictParams {
        run_id,
        task_id: task_id.to_owned(),
        verifier_run_id: None,
        stage: VerdictStage::Verifier,
        result: VerdictResult::Pass,
        passed: last.and_then(|v| v.passed),
        total: last.and_then(|v| v.total),
        summary: format!("Accepted as is by the person. The check had found:\n{found}"),
    }
}

/// The pass to record when the chat agent marks `id` done and the person said in the chat, since
/// the card about its failed check, that they take it.
pub(in crate::domains) fn told_in_chat(
    c: &Core,
    caller: &Caller,
    id: &str,
    to: Option<TaskIntent>,
    now_ms: i64,
) -> Result<Option<RecordVerdictParams>, CaptainError> {
    if caller.kind != Role::Captain || to != Some(TaskIntent::Done) {
        return Ok(None);
    }
    let task = c.task_get(id)?.task.task;
    let Some(last) = open_check(c, &task.id)? else {
        return Ok(None);
    };
    let open = c.ask_all(&AskListParams {
        state: Some(AskState::Open),
        route_to: Some("user".into()),
        ..AskListParams::default()
    })?;
    let failed = |a: &&Ask| a.kind == AskKind::VerifyFail;
    let (own, others): (Vec<&Ask>, Vec<&Ask>) = open
        .iter()
        .filter(failed)
        .partition(|a| a.task_id.as_ref() == Some(&task.id));
    // What they said before the card was about something else.
    let Some(card) = own.iter().max_by_key(|a| &a.created_at) else {
        return Ok(None);
    };
    let mut titles = Vec::new();
    for t in others.iter().filter_map(|a| a.task_id.as_deref()) {
        titles.push(c.task_row(t)?.title);
    }
    let said = typed_since(c, &card.created_at, now_ms)?;
    let Some(at) = said.iter().rposition(|w| takes(w, &task.title, &titles)) else {
        return Ok(None);
    };
    let held = |w: &String| HOLDS.as_ref().is_none_or(|r| r.is_match(w));
    if said[at + 1..].iter().any(held) {
        return Ok(None);
    }
    Ok(Some(pass(&task.id, card.run_id.clone(), Some(&last))))
}

/// Whether the person's `answer` to a question of the task's own agent takes the task as its last
/// check left it. One asked before that check knew of one gap at most.
pub(in crate::domains) fn told_the_worker(
    c: &Core,
    ask: &Ask,
    answer: &str,
) -> Result<bool, CaptainError> {
    let (AskKind::Question, Some(id), Some(_)) = (ask.kind, &ask.task_id, &ask.run_id) else {
        return Ok(false);
    };
    let task: Task = c.task_get(id)?.task.task;
    if task.intent != TaskIntent::Todo || !takes(answer, &task.title, &[]) {
        return Ok(false);
    }
    let Some(last) = open_check(c, &task.id)? else {
        return Ok(false);
    };
    let one_gap = (last.passed.zip(last.total)).is_some_and(|(p, t)| p + 1 == t);
    Ok(ask.created_at >= last.created_at || one_gap)
}

#[cfg(test)]
#[path = "taken_tests.rs"]
mod tests;
