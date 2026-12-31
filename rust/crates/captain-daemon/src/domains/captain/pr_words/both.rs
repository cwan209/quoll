//! "Yes, post it. Merge #1": two orders in one message, the first the answer to what Quoll asked in
//! the chat. Each alone went through; together both were refused, and the person had two cards to
//! click (real Claude, 12/25).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{Action, NOT, NUMBER, URL, all, is_plain, matches, own_lines, regex, spaced, without};

static END: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"[。；;！!\n]|\.(?:\s|$)"));

/// Quoll offers to post without a question mark: "你同意的话我就发上去", "say so and I post it".
static OFFERS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)[你您].{0,12}(?:同意|点头|确认|说|回|觉得|看过|没问题|没意见|可以|定).{0,12}(?:就|再|我).{0,12}(?:发|回复|贴|评论)",
        r"|(?:说|回)(?:一?[声句])?\s?[“「\x22']?(?:发|好|行|可以|同意).{0,12}我.{0,6}(?:发|回复|贴|评论)",
        r"|\b(?:if you|once you|when you|say|your (?:ok|okay|yes|go-ahead))\b.{0,60}\b(?:post|send|reply)",
        r"|\b(?:post|send|reply)\b.{0,40}\b(?:if you|once you|when you|say|your (?:ok|okay|yes|go-ahead))\b"
    ))
});

static THEN: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)^\s*(?:然后|接着|再|and then|then)\s*[，,]?"));

/// `words` without the sentences that are nothing but an order to post (for a merge or a close) or
/// to merge (for a comment). A sentence that holds anything else stays, and so do words that hold
/// something up.
pub(super) fn only_about(words: &str, action: Action) -> String {
    let other = match action {
        Action::Merge | Action::Close => Action::Comment,
        Action::Comment => Action::Merge,
        Action::Approve | Action::Label => return words.to_owned(),
    };
    let Some(end) = all(&END) else {
        return words.to_owned();
    };
    let is_other = |s: &str| {
        let own = spaced(s);
        other.asked_for(&own)
            && !action.asked_for(&own)
            && !matches(&NOT, &own)
            && is_plain(&without(&THEN, s), other)
    };
    let parts: Vec<&str> = end.split(words).filter(|s| !s.trim().is_empty()).collect();
    let left: Vec<&str> = parts.iter().copied().filter(|s| !is_other(s)).collect();
    if left.is_empty() || left.len() == parts.len() {
        words.to_owned()
    } else {
        // "可以，发。然后把 #5 合了": what was to come first is said.
        without(&THEN, &left.join("\n"))
    }
}

/// Whether `message` offers to post something, without a question mark.
#[must_use]
pub fn offers(message: &str) -> bool {
    matches(&OFFERS, message)
}

/// Whether `message`, which Quoll wrote between a draft for the PR at `url` and the person's `words`,
/// leaves it plain that they mean the draft: news of something else, or one more offer to post it.
/// "嗯，就这么发吧" was refused since the news of a finished task had come in between (real Claude,
/// 12/26). A mere "yes" may be for the news.
#[must_use]
pub fn is_aside(message: &str, words: &str, url: &str) -> bool {
    let shows = message.lines().any(|l| l.trim_start().starts_with('>'));
    let own = only_about(&own_lines(words), Action::Comment);
    if shows || message.contains(['?', '？']) || !Action::Comment.asked_for(&spaced(&own)) {
        return false;
    }
    let ours = url.rsplit('/').next().unwrap_or_default();
    numbers(message).contains(ours) == offers(message)
}

/// The numbers of the PRs that `text` names.
pub(super) fn numbers(text: &str) -> BTreeSet<&str> {
    [&NUMBER, &URL]
        .into_iter()
        .filter_map(|re| all(re))
        .flat_map(|re| re.captures_iter(text))
        .filter_map(|c| c.get(2).map(|m| m.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL2: &str = "https://github.com/acme/app/pull/2";

    #[test]
    fn news_between_a_draft_and_the_order_to_post_it_changes_nothing() {
        let news = "[导出 CSV] 做完了，#3 的检查也过了。";
        assert!(is_aside(news, "嗯，就这么发吧", URL2));
        assert!(is_aside(
            "#3 过了。Mira 那条你说一声“发”，我就评论到 #2 上。",
            "发吧",
            URL2
        ));
        for (message, words) in [
            (news, "好"),
            (news, "嗯"),
            ("要合并 #3 吗？", "发吧"),
            ("#2 又有新提交。", "发吧"),
            ("#3 过了。你同意我就回复 Ana。", "发吧"),
            ("改了一句：\n\n> Yes.", "发吧"),
        ] {
            assert!(!is_aside(message, words, URL2), "{message} {words}");
        }
    }

    #[test]
    fn an_order_to_post_beside_it_is_no_part_of_the_merge() {
        let left = |words: &str, action| only_about(words, action);
        assert_eq!(left("可以，发。把 #1 合了", Action::Merge), "把 #1 合了");
        assert_eq!(left("可以，发。把 #1 合了", Action::Comment), "可以，发");
        let then = "可以，发。然后把 #1 合了";
        assert_eq!(left(then, Action::Merge).trim(), "把 #1 合了");
        assert_eq!(left(then, Action::Comment), "可以，发");
        for words in [
            "先不发。把 #1 合了",
            "发完再说。把 #1 合了",
            "把 #1 合了",
            "发吧",
        ] {
            assert_eq!(left(words, Action::Merge), words);
        }
    }
}
