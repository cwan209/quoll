//! The one choice of a card that closes its PRs. Quoll words these buttons itself: "两个都关" was no known word
//! for it, after "两个都关闭" had been one (real Claude, 12/28, a second card both times).

use std::sync::LazyLock;

use regex::Regex;

use super::several::{answered, is_list, is_named, names_only_this_or_its};
use super::{Action, NOT, UNMERGED, is_card_of, matches, regex, replaced};

/// "都留着", "keep both".
static KEEPS: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"留|开着|放着"));

/// Whether the person clicked the only choice of the card `question` that says yes to closing the PR at
/// `url`, alone or with the others that the card names: every other choice says no.
#[must_use]
pub fn is_the_yes_to_close(question: &str, options: &[String], answer: &str, url: &str) -> bool {
    let plainly = |t: &str| replaced(&UNMERGED, t, " $1");
    let question = plainly(question);
    let one = is_card_of(&question, url) && Action::Close.asked_for(&question);
    let asks = one || (is_named(&question, url) && is_list(&question, Action::Close));
    if !asks || Action::Merge.asked_for(&question) {
        return false;
    }
    let is_no = |o: &str| matches(&NOT, o) || matches(&KEEPS, o);
    let choices = options.iter().map(|o| plainly(o.trim()));
    let (no, yes): (Vec<String>, Vec<String>) = choices.partition(|o| is_no(o));
    let answer = plainly(answer.trim());
    let of_all = answered(&question, &answer)
        .is_some_and(|words| names_only_this_or_its(&question, &words, url));
    !no.is_empty() && yes == [answer] && of_all
}

#[cfg(test)]
mod tests {
    use super::super::tests::PR;
    use super::*;

    const OTHER: &str = "https://github.com/acme/site/pull/42";

    #[test]
    fn the_only_yes_of_a_card_closes_what_it_asks_for() {
        let card = |q: &str| format!("{q}\n{PR} （Kettle）\n{OTHER} （Table）");
        let click = |q: &str, all: &[&str], answer: &str, url: &str| {
            let all: Vec<String> = all.iter().map(|o| (*o).to_owned()).collect();
            is_the_yes_to_close(&card(q), &all, answer, url)
        };
        for q in [
            "关闭 #41 和 #42？",
            "关闭 #41 和 #42，不合并？",
            "Close #41 and #42?",
        ] {
            for yes in [
                "两个都关",
                "都关",
                "关 #41 和 #42",
                "好",
                "两个都关，不合并",
            ] {
                for no in ["都留着", "先不关", "Leave them"] {
                    assert!(click(q, &[yes, no], yes, PR), "{q} {yes} {no}");
                    assert!(click(q, &[yes, no], yes, OTHER), "{q} {yes} {no}");
                    assert!(!click(q, &[yes, no], no, PR), "{q} {no}");
                }
            }
        }
        let q = "关闭 #41 和 #42？";
        // Two that say yes, no way to say no, words of their own, another number of them.
        assert!(!click(q, &["关 #41", "两个都关", "都留着"], "两个都关", PR));
        assert!(!click(q, &["两个都关"], "两个都关", PR));
        assert!(!click(q, &["两个都关", "都留着"], "嗯嗯", PR));
        assert!(!click(q, &["三个都关", "都留着"], "三个都关", PR));
        // Only one of them.
        assert!(click(q, &["只关 #41", "都留着"], "只关 #41", PR));
        assert!(!click(q, &["只关 #41", "都留着"], "只关 #41", OTHER));
        // A card that asks for something else.
        for q in [
            "合并 #41 和 #42？",
            "关闭 #41，合并 #42？",
            "看看 #41 和 #42？",
        ] {
            assert!(!click(q, &["好", "都留着"], "好", PR), "{q}");
        }
    }
}
