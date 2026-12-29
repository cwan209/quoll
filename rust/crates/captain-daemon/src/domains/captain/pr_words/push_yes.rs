//! "Do you want me to push it and open a draft PR?" "looks good": a plain yes to one question of
//! Quoll's. It got a card that asked the same again (real Claude, 12/29).

use std::sync::LazyLock;

use regex::Regex;

use super::push_it::{LATER, NOT, OPEN, PUSH, sentences};
use super::{matches, own_lines, regex, without};

static CLEAR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:(?:it |that |this |all )?(?:looks|sounds) (?:good|great|fine|ok|okay|right)(?: to me)?|lgtm|that works|",
        r"yes|yep|yeah|yup|y|ok|okay|sure|of course|absolutely|definitely|go ahead|go for it|(?:please )?do (?:it|that|so)|please do)\b|",
        r"看(?:起来|着|上去)?(?:不错|可以|没问题|挺好)|没问题|没毛病|可以|同意|当然|是的|对的?|好[的啊呀吧]?|行[啊吧]?|嗯+|👍|✅",
    ))
});
static WITH_IT: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)\b(?:please|pls|thanks|thank you|thx)\b|谢谢|[啊呀吧了\s\p{P}]"));
/// What is asked begins with the push itself. "要我取消推送吗？" and "Should I skip the push?" name one too,
/// and a yes to them was a yes to pushing (exploratory TQ163, 12/29).
static BEGINS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:\W|\b(?:to|just|also|now|then|ok|okay|ready|i|we)\b|现在|先|就|直接|帮你|替你|也|再|可以|能|我|你|来|[把将][^推]{1,60})*",
        r"(?:\b(?:push|open|raise|create|make|submit|file|put up|send)\b|推|开|提|发|建|创建)",
    ))
});
/// How Quoll asks whether it should.
static LEAD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:(?:do|would|did) you )?(?:want|like|need) me to\b|\b(?:shall|should|can|may|could) i\b|",
        r"\bis it (?:ok|okay|fine|all right) (?:if i|to)\b|",
        r"(?:你?(?:要不要|需不需要|是否需要|是否要|需要|想让|想要|要))\s*(?:让)?我|要不要|我(?:现在)?(?:可以|能)?(?:帮你|替你|来|就)",
    ))
});
/// Where the PR goes is no push to that branch.
static INTO: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(?P<pr>\b(?:prs?|pull requests?)) (?:to|into|against|for) (?:the )?(?:main|master|trunk)\b",
    )
});
/// More than the one thing, or a choice.
static SEVERAL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\b(?:or|both|either|each|every|all|two|three|another|others?|them|these|those|prs|branches|tasks|pull requests|",
        r"merge|close|delete|remove|deploy|release|publish)\b|",
        r"还是|或|两|三|都|几个|分别|各|它们|这些|合并|合掉|关掉|关闭|删|部署|发布|发版",
    ))
});
static JOINS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)[，,;；:：、+&]|\b(?:and|then|also|plus)\b|并且?|然后|接着|顺便|同时|再|和")
});

/// Whether `words` are a yes and nothing else.
#[must_use]
pub fn is_clear_yes(words: &str) -> bool {
    let own = own_lines(words);
    let left = without(&CLEAR, &own);
    // "Looks good?" asks back.
    !own.contains(['?', '？']) && left != own && without(&WITH_IT, &left).trim().is_empty()
}

/// The one question of `message`, `None` when it asks several or none.
#[must_use]
pub fn only_question(message: &str) -> Option<String> {
    let own = own_lines(message);
    let mut all = sentences(&own).filter(|s| s.contains(['?', '？']));
    let one = all.next()?.trim().to_owned();
    all.next().is_none().then_some(one)
}

/// Whether `question`, without the names in it, asks to push (`new_pr`: to open a PR) and nothing else.
#[must_use]
pub fn asks_to_push(question: &str, new_pr: bool) -> bool {
    let Some(joins) = JOINS.as_ref() else {
        return false;
    };
    let plain = INTO.as_ref().map_or_else(
        || question.to_owned(),
        |r| r.replace_all(question, "$pr").into_owned(),
    );
    let parts: Vec<&str> = joins
        .split(&plain)
        .filter(|p| !p.trim().is_empty())
        .collect();
    // What stands before the question itself is news: "The tests pass, shall I push it?"
    let from = parts.iter().position(|p| matches(&LEAD, p)).unwrap_or(0);
    let asked = &parts[from.min(parts.len())..];
    let mine = |p: &&str| {
        let bare = without(&LEAD, p);
        let lead = LEAD.as_ref().and_then(|r| r.find(p));
        let behind = lead.map_or(*p, |m| &p[m.end()..]);
        matches(&BEGINS, behind)
            && (matches(&PUSH, &bare) || matches(&OPEN, &bare))
            && !matches(&NOT, &bare)
            && !matches(&LATER, &bare)
            && !matches(&SEVERAL, &bare)
    };
    !asked.is_empty()
        && asked.iter().all(mine)
        && (!new_pr || asked.iter().any(|p| matches(&OPEN, p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_yes() {
        for yes in [
            "looks good",
            "Looks good to me!",
            "yes",
            "Yes please",
            "ok, go ahead",
            "sure, thanks",
            "do it",
            "LGTM 👍",
            "好",
            "好的",
            "可以",
            "行吧",
            "没问题",
            "嗯，可以",
            "看起来不错",
        ] {
            assert!(is_clear_yes(yes), "{yes}");
        }
        for no in [
            "",
            "thanks",
            "no",
            "looks good but rename it",
            "ok, what changed?",
            "yes, tomorrow",
            "good question",
            "可以吗",
            "好像不对",
            "不行",
            "不可以",
            "好了再说",
            "> looks good",
            "looks good, merge it",
        ] {
            assert!(!is_clear_yes(no), "{no}");
        }
    }

    #[test]
    fn a_question_about_one_push_only() {
        for q in [
            "Do you want me to push that branch of door-log to GitHub and open a draft pull request?",
            "Should I push it?",
            "The tests pass and it is committed, shall I push it and open a draft PR to main?",
            "要不要我推上去并开一个 draft PR？",
            "要我把这个分支推到 GitHub，再开个草稿 PR 吗？",
            "需要我推上去吗？",
        ] {
            assert!(asks_to_push(q, false), "{q}");
        }
        for q in [
            "Should I push it or leave it?",
            "Should I push both?",
            "Should I push it and merge it?",
            "Should I push it and update the ticket?",
            "Should I update the ticket and push it?",
            "Should I push it to main?",
            "Should I force push it?",
            "Should I push it once the tests pass?",
            "Shall I open the two PRs?",
            "Does that look right?",
            "要我推上去，还是你自己来？",
            "要我推上去并合并吗？",
            "要我推上去，顺便更新工单吗？",
            "两个都推吗？",
        ] {
            assert!(!asks_to_push(q, false), "{q}");
        }
        assert!(!asks_to_push("Should I push it?", true));
        assert!(asks_to_push("Shall I open a draft PR from it?", true));
    }

    #[test]
    fn one_question_only() {
        assert_eq!(only_question("Done. Push it?").as_deref(), Some("Push it?"));
        assert_eq!(only_question("Push it? Rename it too?"), None);
        assert_eq!(only_question("Done."), None);
    }

    /// Exploratory TQ163, 12/29.
    #[test]
    fn a_yes_to_something_else_about_a_push_is_none() {
        for q in [
            "Should I skip the push?",
            "Should I cancel the push?",
            "Do you want me to undo the push?",
            "Should I retry the push?",
            "要我取消推送吗？",
            "要我撤回推送吗？",
            "需要我跳过推送吗？",
            "Should I leave the push to you?",
            "要我把推送留给你吗？",
            "Do you want me to delay the push?",
            "Should I look into why push hangs?",
            "Should I make the PR smaller?",
            "Should I send you the PR link?",
            "Should I push it to staging?",
            "要我推到生产环境吗？",
        ] {
            assert!(!asks_to_push(q, false), "{q}");
        }
        for q in [
            "Push it?",
            "推上去吗？",
            "Ready to push it?",
            "要我现在就把它推上去吗？",
            "需要我推送吗？",
            "Shall I just push it and then open a PR?",
            "要不要我帮你开个 PR？",
            "我可以推上去吗？",
            "Want me to push this branch and create a draft PR for it?",
        ] {
            assert!(asks_to_push(q, false), "{q}");
        }
        for asks_back in ["looks good?", "ok?", "可以？", "没问题？"] {
            assert!(!is_clear_yes(asks_back), "{asks_back}");
        }
    }
}
