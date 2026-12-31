//! Words looked for in a message, as the daemon's search does it: letters of either case.

use std::ops::Range;

/// Where `words` stand in `text`.
#[must_use]
pub fn places(text: &str, words: &str) -> Vec<Range<usize>> {
    // Only ASCII letters change case here, so the places are those of `text` itself.
    let (text, words) = (text.to_ascii_lowercase(), words.to_ascii_lowercase());
    if words.is_empty() {
        return Vec::new();
    }
    let found = text.match_indices(&words);
    found.map(|(at, w)| at..at + w.len()).collect()
}

#[must_use]
pub fn holds(text: &str, words: &str) -> bool {
    !places(text, words).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_in_either_case_at_their_own_places() {
        let text = "İ 登录 Login, login";
        let found = places(text, "LOGIN");
        let found: Vec<&str> = found.into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["Login", "login"]);
        assert!(holds(text, "登录"));
        assert!(!holds(text, ""));
    }
}
