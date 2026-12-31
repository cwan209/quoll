//! "测试一过就并掉", "都收了吧", "跑绿了就放进 main": Quoll understood each of six such orders and the check
//! none, so each cost a card (real Claude, 12/26). They are read as the words the rest of this module
//! knows, so what speaks against an order ("先别收进去") is found the same way.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::regex;

/// Each with what it is read as. Only where nothing but a merge can be meant: "收到了", "收尾" and
/// "可以上了" stay as they are.
static USUAL: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let main = r"\s*(?:到\s*)?(?:main|master|trunk|主分支|主干)(?:\s*(?:里面?|上|去))?";
    let words = [
        (format!("(?i)(?:合并|收|放|并|合){}{main}", "(?:进|到|入)"), "合并"),
        ("(^|[^合])(?:收|并)进去".to_owned(), "${1}合并"),
        ("(^|[^合])并掉".to_owned(), "${1}合掉"),
        ("(^|[^合])(?:收|并)了(吧|[，,。；;！!\\s]|$)".to_owned(), "${1}合了$2"),
        // The condition: said of tests that run, "过" and "绿" are the words known.
        (
            r"(测试|检查|(?i:ci))\s*(?:都|全部?)?一(通过|过|变?绿)\s*就".to_owned(),
            "${1}${2}了就",
        ),
        (
            r"((?:测试|检查|(?i:ci))\s*)?(?:都|全部?)?跑(?:完|过)?(?:之?后)?(?:了|都|全)*(?:没红|没挂|没问题|不红)(?:的话)?\s*就"
                .to_owned(),
            "检查过了就",
        ),
        (r"跑绿了?\s*(?:之?后)?\s*就".to_owned(), "绿了就"),
    ];
    let known = words.into_iter();
    known
        .filter_map(|(re, to)| Some((regex(&re)?, to)))
        .collect()
});

pub(super) fn in_known_words(own: String) -> String {
    USUAL
        .iter()
        .fold(own, |text, (re, to)| match re.replace_all(&text, *to) {
            Cow::Borrowed(_) => text,
            Cow::Owned(new) => new,
        })
}
