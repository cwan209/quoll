//! What a card of Quoll's asks about one PR.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{find_text, matches, regex, shown, urls};

/// A button that merges, approves or closes. "先不合" and "Take that line out, then merge" are none.
static DOES_IT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)^\W*(?:(?:好|可以|是|现在|马上|直接|仍然?|还是|照样|都|全部?|yes|ok|just)[\s，,]*)*(?:合(?:并|进|[了吧掉#\s，,。\d]|$)|批准|关[闭掉]|(?:merge|approve|close)(?:$|[^a-z]))",
    )
});

/// What the card `question` says around `text`; `None` when it does not show it word for word. What
/// a comment itself names is not what the card is about.
fn around_text(question: &str, text: &str) -> Option<String> {
    let found = |card: &String| Some(card.replacen(find_text(card, text)?, " ", 1));
    shown(question).iter().find_map(found)
}

/// Whether the card `question` is about the PR at `url` and no other.
fn is_card_of(question: &str, url: &str) -> bool {
    urls(question) == BTreeSet::from([url.to_owned()])
}

/// Whether one of the choices of `card` merges, approves or closes the PR at `url`, and no other.
#[must_use]
pub fn offers_to_do(card: &str, options: &[String], url: &str) -> bool {
    is_card_of(card, url) && options.iter().any(|o| matches(&DOES_IT, o))
}

/// What a card with words to post says around them.
#[must_use]
pub fn about(card: &str, url: &str, text: &str) -> Option<String> {
    around_text(card, text).filter(|a| is_card_of(a, url))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/3";
    const TEXT: &str = "Yes, added: the list now says since when.";

    fn card(who: &str, n: u64) -> String {
        format!(
            "要在 acme/app#{n}（https://github.com/acme/app/pull/{n}）上用下面这段话回复 {who} 吗？\n\n拟发的评论：\n\"{TEXT}\""
        )
    }

    #[test]
    fn a_card_that_shows_other_words_is_none() {
        assert_eq!(about(&card("Ana", 3), URL, "Something else"), None);
        assert_eq!(about(&card("Ana", 4), URL, TEXT), None);
    }

    #[test]
    fn a_button_that_does_it_offers_it() {
        let ask = |card: &str, option: &str| offers_to_do(card, &[option.to_owned()], URL);
        let one = format!("Merge [#3]({URL})?");
        for t in [
            "合并",
            "合并 #3",
            "好，合吧",
            "现在合并",
            "Merge",
            "merge both",
            "Yes, merge it",
            "关掉",
            "Approve",
        ] {
            assert!(ask(&one, t), "{t}");
        }
        for t in [
            "先不合",
            "不合并",
            "Leave it",
            "合作",
            "改掉那句再合并",
            "Take that line out, then merge",
            "Delete",
        ] {
            assert!(!ask(&one, t), "{t}");
        }
        assert!(!ask(&format!("{one} And {URL}1?"), "Merge"), "two PRs");
    }
}
