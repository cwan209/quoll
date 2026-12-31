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
        r"\b(?:pr|pull request)(?:['’]s)?\s+(?:title|description|body|template|link|url)s?\b|",
        r"\bopen\b[^.,;]{0,30}\bbrowser\b|\bon push\b|\bpush (?:is|was|takes?|took|hangs?|hung|seems?)\b|",
        r"推[荐迟理进测断翻广销动文特算敲论导演]|类推|推出[^去]|打开|",
        r"推送(?:通知|消息|服务|太|很|有点|一直)|(?:这个|那个|这次|上次|刚才的?)推送|",
        r"(?:prs?|pull request)\s*的?(?:链接|地址|网址|标题|描述)",
    ))
});
/// "Don't wait for me, push it": nothing is held up.
pub(super) static NO_WAITING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(?:不用|不必|无需|不要|别)再?(?:等|问)[^，,。；;！!\n]{0,8}|\b(?:don['’]?t|do not|no need to) (?:wait|ask)(?: for)?(?: me)?\b",
    )
});
pub(super) static PUSH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\bpush\b|推|",
        r"\b(?:open|raise|create|file|put up)\b.{0,20}\b(?:prs?|pull requests?)\b|",
        r"\b(?:make|submit|send)(?: (?:it|this|that|as|into|in|over|an?|one|new|quick|draft))* (?:prs?|pull requests?)\b|",
        r"(?:开|提|发|建|创建|提交)(?:[一两几]?个|一下|出|上|吧)*\s*(?:draft|草稿)?\s*的?\s*(?:prs?\b|pull request)",
    ))
});
pub(super) static OPEN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:open|raise|create|file|put up)\b.{0,20}\b(?:prs?|pull requests?)\b|",
        r"\b(?:make|submit|send)(?: (?:it|this|that|as|into|in|over|an?|one|new|quick|draft))* (?:prs?|pull requests?)\b|",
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
        r"\b(?:skip|undo|revert|cancel|delay)\b|取消|撤|跳过|推迟|",
        // Somebody else does it.
        r"\blet (?:him|her|them|(?-i:[A-Z]\w+))\b|(?-i:\b[A-Z][a-z]+) (?:will|is going to|wants to)\b|让|会推|我(?:刚|都)?推了|刚推|",
        // The person does it, or did.
        r"\bi(?:['’]ll|['’]m| will| can| am)\b|\blet me\b|我(?:自己)?来|我自己|我去|已经|推过|",
        // Elsewhere, or by force.
        r"\b(?:main|master|trunk|develop|force|prod|production|staging)\b|生产|线上|上线|测试服|预发|主分支|主干|强推|强制|(?:#|/pull/)\d|",
        // Something to build.
        r"\b(?:script|button|function|feature|implement|add|write|hook|endpoint|api)\b|脚本|按钮|功能|实现|接口",
    ))
});
/// Anywhere in the sentence: not now, or not surely.
pub(super) static LATER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:if|unless|until|once|when|whenever|after|before|later|tomorrow|wait|hold|maybe|should (?:i|we|you))\b|",
        r"等|如果|要是|万一|除非|以后|之后|之前|时候?|[推完好]后|前先|明天|回头|完.{0,12}再推|稍后|晚点|再说|先(?:给|让|发)我",
    ))
});
pub(super) static ASKS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)[?？]|吗|了没|么\s*$|^\W*(?:why|how|who|did)\b|为什么|怎么|多久|谁|推哪")
});
/// "Can you push it?" asks for it all the same.
pub(super) static POLITE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)\b(?:can|could|would|will) you\b|\bplease\b|能不能|能否|可不可以|麻烦|帮(?:我|忙)|你能|[行好]吗",
    )
});
/// Where another thought begins: "don't merge but push".
pub(super) static BUT: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)[，,:：（）()]|\b(?:but|just|though|then|and)\b|但是?|不过|只"));
/// Holds up whatever Quoll is about to do, also behind a sigh: "嗯，等一下" and "oh wait" did not
/// (exploratory TQ162, 12/29).
static HOLD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^\W*(?:(?:oh|ah|uh|um|h?m+|well|ok|okay|but|actually|sorry|please|on second thoughts?|",
        r"嗯+|哎呀?|啊|哦|噢|呃|诶|不对|抱歉|那就?|还是|暂时|但是?)\W*)*",
        r"(?:no\b|nope\b|nah\b|wait\b|one (?:sec|second|moment|minute)\b|hang on\b|hold (?:on|off|it|up)\b|wrong\b|not that\b|stop\b|not (?:yet|now)\b|never ?mind\b|cancel\b|",
        r"leave it\b|let['’]?s not\b|do(?:n['’]?t| not)(?: do)?(?: (?:it|that))?\W*$|i['’]d rather\b|i(?:['’]ve)? changed my mind\b|",
        r"(?:let me|i(?:['’]d like| want) to) (?:first )?(?:look|see|check|read|think|try)\b|",
        r"等一?等|等一?下|等会|稍等|等我|先[别不等停放缓留]|先(?:给|让)我|别|停|暂缓|慢着|且慢|算了|",
        r"不要|不用|不了|取消|不行|不对|错了|不急|慢点|让我(?:看|想)|让?我(?:先|再)(?:看|想|试|检查)|我?改主意|我?反悔)",
    ))
});

pub(super) fn sentences(own: &str) -> impl Iterator<Item = &str> {
    own.split_inclusive(['。', '；', ';', '！', '!', '？', '?', '\n'])
        .flat_map(|s| s.split(". "))
        .filter(|s| !s.trim().is_empty())
}

static NO_WORRIES: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)\bno (?:worries|problem|rush|hurry)\b"));
static AFTER_HOLD: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)\b(?:it|that|for now)\b|[了吧啊呀\s\p{P}]"));

/// Whether `part` holds it up and says nothing else: "别合" speaks of the merge.
fn only_holds(part: &str) -> bool {
    matches(&HOLD, part)
        && without(&AFTER_HOLD, &without(&HOLD, part))
            .trim()
            .is_empty()
}

/// Whether one of the parts behind the last push of `sentence` holds it up: "推吧，算了".
fn held_behind(sentence: &str) -> bool {
    let Some(but) = BUT.as_ref() else {
        return true;
    };
    let parts: Vec<&str> = but.split(sentence).collect();
    let last = parts.iter().rposition(|p| matches(&PUSH, p));
    let behind = last.map_or(0, |n| n + 1);
    parts[behind..].iter().any(|p| only_holds(p))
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
    let own = without(&NO_WORRIES, &own_lines(text));
    without(&OTHER, &without(&NO_WAITING, &own))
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
        if told && held_behind(s) {
            return false;
        }
        let found = pushes(s, what);
        if found.is_empty() {
            continue;
        }
        let asks = matches(&ASKS, s) && !matches(&POLITE, s);
        if asks || found.contains(&true) || matches(&LATER, s) || held_behind(s) {
            return false;
        }
        told = true;
    }
    told
}

/// "Don't push", in so many words, and a stop that stands by itself: no matter for a model. "别忘了推" is
/// an order.
static FORBIDS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:别|不要|不用|不许|不能|不准|勿|先不|不|暂停|取消|停止|撤回?|跳过)\s*(?:再|急着|自动|直接|给我|帮我)?\s*(?:把[^，,。；;！!？?\n]{0,12})?(?:推|push|[开提发建]\s*(?:个|一个)?\s*pr)|",
        r"\b(?:don['’]?t|do not|not|never|no|stop|cancel|without|skip|undo|revert)\s+(?:\w+\s+)?(?:push|open)(?:ing)?\b",
    ))
});

/// Whether `text` says outright not to push, or ends in a stop.
#[must_use]
pub fn forbids_push(text: &str) -> bool {
    let own = plain(text);
    let held = |s: &str| BUT.as_ref().is_none_or(|b| b.split(s).any(only_holds));
    matches(&FORBIDS, &own) || sentences(&own).any(held)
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
            "push it to develop",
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

    /// Exploratory TQ162-164, 12/29.
    #[test]
    fn a_stop_behind_a_sigh_is_heard() {
        for stop in [
            "nope",
            "one sec",
            "hold up",
            "wrong one",
            "don't do it",
            "不行",
            "错了，是另一个",
            "不急",
            "让我看看先",
            "oh wait",
            "actually, don't",
            "actually no",
            "hmm, wait",
            "hang on",
            "not now",
            "leave it",
            "let's not",
            "I changed my mind",
            "on second thought, no",
            "please stop",
            "sorry, wait",
            "let me look first",
            "嗯，等一下",
            "哎等等",
            "啊先别",
            "暂时不用",
            "还是算了",
            "先放着",
            "暂缓",
            "还是别了",
            "不了",
            "我改主意了",
            "稍等",
            "且慢",
            "先停一下",
            "等我看完",
            "我先看看",
            "先给我看看",
        ] {
            assert!(stops_push(stop), "{stop}");
        }
        for on in [
            "ok",
            "great",
            "what is left?",
            "how long will it take?",
            "I'll wait",
            "no worries",
            "no problem",
            "好的",
            "还有多久",
            "辛苦了",
            "等你好消息",
            "the login page is not done",
        ] {
            assert!(!stops_push(on), "{on}");
        }
        for taken_back in [
            "push it. Actually wait",
            "push it. hmm, no",
            "推吧。等等",
            "推吧，算了",
            "push it, no wait",
        ] {
            assert!(!says_push(taken_back), "{taken_back}");
        }
        for still in [
            "推吧，别合",
            "push it, no rush",
            "推吧，不用管测试",
            "No, push it",
        ] {
            assert!(says_push(still), "{still}");
        }
    }

    #[test]
    fn a_push_that_is_only_spoken_of_is_no_order() {
        for no in [
            "我推了",
            "推哪个分支",
            "review 完 PR 再推",
            "取消推送",
            "撤回推送",
            "把推送撤了",
            "推送太慢了",
            "推动一下进度",
            "改 A 和 B，以此类推",
            "推出新版本",
            "写一条推文",
            "这个推送是谁做的",
            "skip push",
            "git push hangs on my machine",
            "why does push take so long",
            "push it to prod",
            "推到生产环境",
            "CI runs on push",
            "Rosa 会推",
            "Rosa will push it",
            "let Rosa push it",
            "让 Rosa 推",
        ] {
            assert!(!says_push(no), "{no}");
        }
        for no in [
            "发 PR 链接给我",
            "send me the PR link",
            "send me a link to the PR",
            "make the PR smaller",
            "make sure the PR is green",
            "submit a review on the PR",
            "open that PR in my browser",
            "打开 PR 看看",
            "提 PR 的时候带上截图",
            "让 Rosa 开 PR",
            "Kim is going to open the PR",
        ] {
            assert!(!says_open_pr(no) && !says_push(no), "{no}");
        }
        for yes in [
            "make a PR",
            "make it a PR",
            "send a PR",
            "submit it as a draft PR",
            "提交 PR",
            "发 PR",
            "open the PR for the login page",
        ] {
            assert!(says_open_pr(yes), "{yes}");
        }
        for yes in [
            "go ahead and push",
            "push this to GitHub",
            "先推上去",
            "推出去吧",
            "推送吧",
            "帮我推送",
            "推送到 GitHub",
            "把登录页推上去",
            "那就推吧",
        ] {
            assert!(says_push(yes), "{yes}");
        }
    }

    #[test]
    fn an_outright_no_is_no_matter_for_a_model() {
        for no in [
            "先别推",
            "别把它推上去",
            "不要推，等我",
            "先不开 PR",
            "don't push yet",
            "please do not open a PR",
            "never push that",
            "取消推送",
            "推吧，算了",
            "push it. Actually wait",
            "推吧。等等",
            "不用给我提 PR",
        ] {
            assert!(forbids_push(no), "{no}");
        }
        for unsure in [
            "推吧，出问题再说",
            "push it and ping me when it's done",
            "别忘了推",
            "don't forget to push",
            "送上 GitHub 吧",
            "开个 PR 我来看",
            "推吧，别合",
            "push it if you are done",
        ] {
            assert!(!forbids_push(unsure), "{unsure}");
        }
    }
}
