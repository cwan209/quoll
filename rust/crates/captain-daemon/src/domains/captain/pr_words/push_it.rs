//! Whether the person's own words tell Quoll to push a task's branch and open its PR. "I meant you can
//! still push" got a command to run by hand (Luke, 12/28).
//!
//! A wrong yes puts the task's own branch on a draft PR, which Quoll does with finished work anyway, and
//! merges nothing: so unlike an order to merge, words around it that nobody knows do not spoil it.

use std::sync::LazyLock;

use regex::Regex;

use super::{matches, own_lines, regex, without};

/// A push or an open PR that is no order: "the push failed", "push notifications", "merge the open PR".
static OTHER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:the|a|an|that|this|last|every|each|any|all|his|her|their|my|your|our)\s+(?:push|open)\b|",
        r"\bpush(?:\s+|-)(?:back|notifications?|messages?|buttons?)\b|",
        r"\b(?:pr|pull request)(?:['’]s)?\s+(?:title|description|body|template)s?\b|",
        r"推[荐迟理进测断翻广销]|推送(?:通知|消息|服务)",
    ))
});
/// "Don't wait for me, push it": nothing is held up.
static NO_WAITING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(?:不用|不必|无需|不要|别)再?(?:等|问)[^，,。；;！!\n]{0,8}|\b(?:don['’]?t|do not|no need to) (?:wait|ask)(?: for)?(?: me)?\b",
    )
});
pub(super) static PUSH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\bpush\b|推|",
        r"\b(?:open|raise|create|make|submit|file|put up|send)\b.{0,20}\b(?:prs?|pull requests?)\b|",
        r"(?:开|提|发|建|创建|提交)(?:[一两几]?个|一下|出|上|吧)*\s*(?:draft|草稿)?\s*的?\s*(?:prs?\b|pull request)",
    ))
});
pub(super) static OPEN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:open|raise|create|make|submit|file|put up|send)\b.{0,20}\b(?:prs?|pull requests?)\b|",
        r"(?:开|提|发|建|创建|提交)(?:[一两几]?个|一下|出|上|吧)*\s*(?:draft|草稿)?\s*的?\s*(?:prs?\b|pull request)",
    ))
});
/// "Once I've pushed": a PR is only opened from a branch that is on GitHub, so that has happened.
static PUSHED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:once|when|after|as soon as) (?:i(?:['’]ve| have)?|it(?:['’]s| is| has been)?|that(?:['’]s| is)?) (?:been )?push(?:ed)?(?: (?:it|that|this))?(?: up)?\b[,，]?|",
        r"等?我?(?:推|push)\s*(?:完了?|好了?|上去了?|了)(?:以后|之后|后)?[，,]?",
    ))
});
/// Beside the push, in the same part of a sentence.
pub(super) static NOT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)n['’]t\b|\b(?:dont|cant|wont|no|not|never|without|stop|cannot|avoid|instead of|failed)\b|不|别|勿|没|未|停|失败|",
        // The person does it, or did.
        r"\bi(?:['’]ll|['’]m| will| can| am)\b|\blet me\b|我(?:自己)?来|我自己|让我|我去|已经|推过|",
        // Elsewhere, or by force.
        r"\b(?:main|master|force)\b|主分支|主干|强推|强制|(?:#|/pull/)\d|",
        // Something to build.
        r"\b(?:script|button|function|feature|implement|add|write|hook|endpoint|api)\b|脚本|按钮|功能|实现|接口",
    ))
});
/// Anywhere in the sentence: not now, or not surely.
pub(super) static LATER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:if|unless|until|once|when|whenever|after|before|later|tomorrow|wait|hold|maybe|should (?:i|we|you))\b|",
        r"等|如果|要是|万一|除非|以后|之后|之前|[推完好]后|前先|明天|回头|稍后|晚点|再说|先(?:给|让|发)我",
    ))
});
static ASKS: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"[?？]|吗|了没|么\s*$"));
/// "Can you push it?" asks for it all the same.
static POLITE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)\b(?:can|could|would|will) you\b|\bplease\b|能不能|能否|可不可以|麻烦|帮(?:我|忙)|你能|[行好]吗",
    )
});
/// Where another thought begins: "don't merge but push".
static BUT: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)[，,:：（）()]|\b(?:but|just|though|then|and)\b|但是?|不过|只"));
/// Holds up whatever Quoll is about to do.
static HOLD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)^\W*(?:no\b|wait\b|hold (?:on|off|it)\b|stop\b|not yet\b|never ?mind\b|cancel\b|等一?等|等一?下|等会|先别|先不|先等|别|停|慢着|算了|不要|不用|取消)",
    )
});

pub(super) fn sentences(own: &str) -> impl Iterator<Item = &str> {
    own.split_inclusive(['。', '；', ';', '！', '!', '？', '?', '\n'])
        .flat_map(|s| s.split(". "))
        .filter(|s| !s.trim().is_empty())
}

/// The parts of `sentence` that speak of a push or a new PR, each with whether it says not to.
fn pushes(sentence: &str, what: &LazyLock<Option<Regex>>) -> Vec<bool> {
    let Some(but) = BUT.as_ref() else {
        return vec![true];
    };
    but.split(sentence)
        .filter(|part| matches(what, part))
        .map(|part| matches(&NOT, &without(&POLITE, part)))
        .collect()
}

fn plain(text: &str) -> String {
    without(&OTHER, &without(&NO_WAITING, &own_lines(text)))
}

/// Whether `text` tells Quoll to push now, and says nothing against it.
#[must_use]
pub fn says_push(text: &str) -> bool {
    told(&plain(text), &PUSH)
}

/// Whether `text` tells Quoll to open a PR now from what is pushed already.
#[must_use]
pub fn says_open_pr(text: &str) -> bool {
    told(&without(&PUSHED, &plain(text)), &OPEN)
}

fn told(own: &str, what: &LazyLock<Option<Regex>>) -> bool {
    let mut told = false;
    for s in sentences(own) {
        let found = pushes(s, what);
        if found.is_empty() {
            continue;
        }
        let asks = matches(&ASKS, s) && !matches(&POLITE, s);
        if asks || found.contains(&true) || matches(&LATER, s) {
            return false;
        }
        told = true;
    }
    told
}

/// Whether `text`, written after such words, takes them back.
#[must_use]
pub fn stops_push(text: &str) -> bool {
    let own = plain(text);
    let mut all = sentences(&own);
    all.any(|s| {
        let found = pushes(s, &PUSH);
        matches(&HOLD, s) || found.contains(&true) || (!found.is_empty() && matches(&LATER, s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pr_from_what_they_pushed() {
        for yes in [
            "give me the push command and raise the PR then",
            "I've pushed fix/login, raise the PR",
            "I'll push it myself, then open a draft PR",
            "once I've pushed, open the PR",
            "给我 push 命令，推完再提个 PR",
            "我推完后你开个 PR",
            "Open the PR",
        ] {
            assert!(says_open_pr(yes), "{yes}");
        }
        for no in [
            "push it",
            "don't open a PR yet",
            "先别开 PR",
            "open a PR after the tests pass",
            "should I open a PR?",
            "I'll open the PR myself",
            "the PR title is wrong",
        ] {
            assert!(!says_open_pr(no), "{no}");
        }
    }

    #[test]
    fn an_order_to_push_is_one_however_it_is_put() {
        for yes in [
            "I meant you can still push",
            "push it",
            "ok, push",
            "Can you push it?",
            "please open the PR",
            "don't merge it, but push",
            "Don't wait for me, push it.",
            "raise a draft PR for that",
            "I've pushed, raise the PR then",
            "推吧",
            "推上去",
            "可以推了",
            "先别合，可以推",
            "不用等我，直接推",
            "开个 PR",
            "帮我提个 draft PR",
            "能不能推一下？",
            "> don't push\npush it",
        ] {
            assert!(says_push(yes), "{yes}");
        }
    }

    #[test]
    fn what_is_no_order_to_push_now_is_none() {
        for no in [
            "looks good",
            "don't push yet",
            "you can't push there",
            "push it but don't open a PR",
            "did you push it?",
            "why did the push fail?",
            "push it once Rosa agrees",
            "When the tests pass, push it",
            "I'll push it myself",
            "push it to main",
            "force push it",
            "push that to #12",
            "add a script to push images",
            "merge the open PR",
            "send push notifications",
            "make the PR title shorter",
            "> push it\nwhat does this mean",
            "别推",
            "先不要开 PR",
            "推了吗",
            "推之前先给我看看",
            "等 Rosa 点头，再推",
            "我自己来推",
            "推荐一个库",
            "推迟到下周",
        ] {
            assert!(!says_push(no), "{no}");
        }
    }

    #[test]
    fn a_later_word_can_take_it_back() {
        for stop in [
            "wait",
            "no, don't",
            "等一下",
            "先别推",
            "don't push yet",
            "push it tomorrow",
        ] {
            assert!(stops_push(stop), "{stop}");
        }
        for on in ["thanks", "谢谢", "and push the docs too", "what is next?"] {
            assert!(!stops_push(on), "{on}");
        }
    }
}
