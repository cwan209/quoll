//! "Post the one for Ana", said in the chat while the card with those words is open: once they stand
//! on the PR, that card asks for nothing any more.

use super::{around_text, is_card_of};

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
}
