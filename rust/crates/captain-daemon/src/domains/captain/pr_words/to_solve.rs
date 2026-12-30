//! The card that tells how a conflict goes away: "解决 #182 的冲突，推到 nilsholm 的分支上，然后合并 #182 吗？". Its button said
//! only "合并 #182", and the push of the solution cost a second card, three of three (real Claude, 12/29).

use std::sync::LazyLock;

use regex::Regex;

use super::several::{is_named, names_only_this_or_its};
use super::{NOT, is_card_of, matches, own_lines, regex};

/// Solved, and then pushed to the PR's branch, in one sentence. What is in between may not turn it round.
static SOLVES_THERE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:解决[^。！!？?\n不别没未等问]{0,60}冲突|冲突[^。！!？?\n不别没未等问]{0,12}(?:解决|处理|解掉))",
        r"[^。！!？?\n不别没未等问]{0,40}推(?:送)?(?:到|回|上|进)[^。！!？?\n不别没未等问]{0,80}?(?:分支|#\d)|",
        r"\b(?:resolve|solve|fix)\b[^.!?\n]{0,60}\bconflicts?\b[^.!?\n]{0,40}\bpush\b[^.!?\n]{0,60}\b(?:branch|to #\d)",
    ))
});
static TURNED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)\b(?:not|never|without|don['’]?t|before|after you|wait|ask|new branch|separate|another)\b|新分支|另一?个?分支|新的分支|自己解决",
    )
});

/// "如果有冲突，我先解决，推到它们各自的分支上，不再另问", on a card for three PRs: the pushes to two of them cost a card each
/// (real Claude, 12/30).
static OF_EACH: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)各自|它们|每一?个|\b(?:their|each)\b"));

/// Whether the person clicked the one yes of the card `question`, which is about the PR at `url`, alone or as one of
/// several that it says it of, and says that its conflict is solved and the solution goes to its branch.
#[must_use]
pub fn is_the_yes_to_solve(question: &str, options: &[String], answer: &str, url: &str) -> bool {
    let alone = is_card_of(question, url);
    if !(alone || is_named(question, url) && names_only_this_or_its(question, answer, url)) {
        return false;
    }
    let own = own_lines(question);
    let plan = super::all(&SOLVES_THERE).and_then(|r| r.find(&own));
    let answer = answer.trim();
    let (no, yes): (Vec<&str>, Vec<&str>) =
        (options.iter().map(|o| o.trim())).partition(|o| matches(&NOT, o));
    let holds = |p: &str| !matches(&TURNED, p) && (alone || matches(&OF_EACH, p));
    plan.is_some_and(|p| holds(p.as_str())) && !no.is_empty() && yes == [answer]
}

#[cfg(test)]
mod tests {
    use super::super::tests::PR;
    use super::*;

    fn clicked(body: &str, options: &[&str], answer: &str) -> bool {
        let options: Vec<String> = options.iter().map(|o| (*o).to_owned()).collect();
        is_the_yes_to_solve(&format!("{body} {PR}"), &options, answer, PR)
    }

    #[test]
    fn a_click_on_such_a_card_covers_the_push() {
        let two = ["合并 #41", "先不动 #41"];
        for body in [
            "解决珠子店 #41 的冲突，推到 nilsholm 的分支 tilde/lamp-dust 上，然后合并 #41 吗？",
            "合并夜校的 #41 吗？是 nilsholm 开的。它和刚合并的 #40 改了同一句，有冲突：我先解决，推到 nilsholm 的分支 tilde/bikes 上，检查通过后合并，不再另问。",
            "Resolve the conflict in #41, push it to Nils's branch, then merge #41?",
        ] {
            assert!(clicked(body, &two, two[0]), "{body}");
            assert!(!clicked(body, &two, two[1]), "{body}");
            assert!(!clicked(body, &two, "那就合吧，不过先等 Rosa"), "{body}");
            // Two that say yes: which one covers the push is not for a pattern.
            let three = ["合并 #41", "只解决冲突", "先不动 #41"];
            assert!(!clicked(body, &three, three[0]), "{body}");
        }
    }

    #[test]
    fn a_click_on_a_card_for_several_covers_each() {
        let of = |n: &str| PR.replace("41", n);
        let is = |body: &str, yes: &str, n: &str| {
            let body = format!("{body} {} {} {}", of("40"), of("41"), of("42"));
            is_the_yes_to_solve(&body, &[yes.to_owned(), "先不合".into()], yes, &of(n))
        };
        let ask = "检查通过后，合并珠子店的 #40、#41 和 #42 吗？";
        let each = format!("{ask}如果有冲突，我先解决，推到它们各自的分支上，不再另问。");
        for n in ["40", "41", "42"] {
            assert!(is(&each, "检查通过后合并 #40、#41 和 #42", n), "{n}");
            assert!(is(&each, "都合并", n), "{n}");
        }
        let long = format!(
            "合并 #40、#41 和 #42 吗？ 写胶水要盖好盖子，冲突已解决，检查已通过，现在就能合。写垫子五月洗，冲突正在解决，检查通过后再合。写垫子只借给学校，等 #41 合并后解决冲突，检查通过后再合。{}",
            "如果有冲突，我先解决，推到它们各自的分支上，不再另问。"
        );
        assert!(is(&long, "合并 #40、#41 和 #42", "42"));
        assert!(!is(&each, "合并 #40 和 #42", "41"));
        assert!(!is(&each, "都合并", "43"));
        // Said of one of them, and of none.
        let one = format!("{ask}#40 有冲突，我先解决，推到 #40 的分支上。");
        assert!(!is(&one, "都合并", "41"));
        assert!(!is(ask, "都合并", "41"));
    }

    #[test]
    fn any_other_card_does_not() {
        let two = ["合并 #41", "先不动 #41"];
        for body in [
            "合并 #41 吗？",
            "合并 #41 吗？它有冲突。",
            "解决 #41 的冲突，然后合并 #41 吗？",
            "解决 #41 的冲突，但不推到 nilsholm 的分支，合并 #41 吗？",
            "#41 的冲突 nilsholm 自己解决，推到 TA 的分支后合并 #41 吗？",
            "解决 #41 的冲突，推到新分支上，然后合并吗？",
            "Resolve the conflict in #41 and push it to a new branch?",
        ] {
            assert!(!clicked(body, &two, two[0]), "{body}");
        }
        let other = PR.replace("41", "42");
        let body = format!("解决 #42 的冲突，推到 nilsholm 的分支上，然后合并 #42 吗？ {other}");
        let options = two.map(str::to_owned);
        assert!(!is_the_yes_to_solve(&body, &options, two[0], PR));
    }
}
