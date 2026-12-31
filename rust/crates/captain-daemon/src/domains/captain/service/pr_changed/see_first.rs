//! Whether the person wants to see a change before it goes into their PR. "441 检查没过吧，改一下，改好先给我看" was on the PR
//! for 3 min before they saw it (real Claude, 12/30), and so would "改好我过一眼" have been (exploratory TQ184, 12/30).
//! Whether they have said yes since, or meant something else, is for a model to read: too much found here costs a
//! few seconds, too little is a push they had not agreed to.

use std::sync::LazyLock;

use regex::Regex;

use crate::domains::captain::pr_words::says_number;

/// Who speaks of themselves beside a change may want a say in it: a list of words for looking always lacked some.
static LOOK_FIRST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)我|先(?:别|不要|不)\s*(?:推|传|提交|上去|发|往)|先(?:存|攒|留|放)|暂时|截(?:个|张|一张)?图|对比|预览|草稿|本地|",
        r"推(?:上去)?之?前|(?:再|才|天|周[一二三四五六日末]|点|后|一起)\s*(?:直接|就)?\s*推|",
        r"\b(?:i|me|my)\b|\bbefore (?:(?:you|it|we|they) )?(?:push|goes?|send|put|upload)\w*|\b(?:local|locally|draft|screenshot|preview|paste|hold off|until)\b",
    ))
    .ok()
});

/// "不用给我看", "别再问我", and what says nothing of a look at the change: "我觉得太长", "let me know".
static NO_NEED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:别|不要|不用|不必|无需)(?:再|老|来|先)*[给让发问]\s*我(?:看|过目|瞧|确认|检查)*|(?:告诉|通知)我|",
        r"我(?:觉得|感觉|以为|看着|看了|看过了|看(?:也|都)?(?:行|可以|没问题|没事)|也|刚|在|改天|开会|(?:先)?去(?:开会|吃饭|忙|睡|了)|写错了|(?:说|写|定|要|选)的)|",
        r"\b(?:no need to|don['’]?t(?: have to| need to)?) (?:show|send|ask) me\b|\b(?:let me know|tell me|for me)\b|",
        r"\bi (?:just |also |already |still )?(?:think|guess|like|love|said|meant|saw|read)\b|\bi['’]m\b",
    ))
    .ok()
});

/// A number that may be another PR's. "我 10 点在" is none.
static NUMBER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)#\d|\d{2,7}\s*(?:[^\d\sa-z点分秒小天年月日号%个条份岁元块页行次张:：.-]|$)")
        .ok()
});

/// Whether `words` ask to see the change of the PR at `url` first, or of no PR they name.
pub(in crate::domains) fn asks_to_see(words: &[String], url: &str) -> bool {
    let of_it = |w: &str| {
        w.contains(url) || says_number(w, url) || NUMBER.as_ref().is_none_or(|re| !re.is_match(w))
    };
    let first = |w: &str| {
        let left = NO_NEED.as_ref().map(|re| re.replace_all(w, " "));
        let left = left.as_deref().unwrap_or(w);
        LOOK_FIRST.as_ref().is_none_or(|re| re.is_match(left))
    };
    words.iter().any(|w| of_it(w) && first(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_they_want_to_see_first() {
        let url = "https://github.com/acme/app/pull/41";
        let see = |t: &str| asks_to_see(&["好".into(), t.into()], url);
        for t in [
            "41 检查没过吧，改一下，改好先给我看",
            "41 也是没过吧？改好了给我看一眼再说",
            "夜校 41 检查没过吧，改一下，先给我看，我点头了再推",
            "改好先给我看",
            "#41's checks failed, fix it and show me first",
            "#41 能进，不过标题先改短，改好我过一眼",
            "改吧。弄完我瞅一眼",
            "改好发我瞧瞧",
            "改完我检查一下",
            "41 改一下，截图给我",
            "改好先放本地",
            "改完给我看，我 10 点在",
            "41 改一下，我说行就推",
            "41 改一下，周五再直接推",
            "别没给我看就推",
            "shorten the title, I want to see it before it goes up",
            "fix it, but run it by me",
            "改好以后得我签字",
            "先改，推之前问一声",
            "给别人看之前先存着",
            "fix it, and wait for my go",
        ] {
            assert!(see(t), "{t}");
        }
        for t in [
            "41 改一下，改完直接推，别再问我",
            "41 检查没过，你看着改",
            "夜校 454 检查没过吧，改一下，先给我看，我点头了再推",
            "41 改吧，iPad 我改天自己看",
            "41 改一下，不用给我看",
            "#41 能进，不过标题先改短，我看着太长",
            "改一下，改好告诉我",
            "先别合，改一下",
            "改一下，先不合",
            "don't merge yet, fix it before you merge",
            "#41 can go in, but shorten the title first, no need to show me",
        ] {
            assert!(!see(t), "{t}");
        }
    }
}
