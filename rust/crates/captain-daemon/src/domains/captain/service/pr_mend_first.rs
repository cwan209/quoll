//! "改一下再合" to Quoll's question whether #289, #290 and #291 are merged although their checks failed. Quoll made a task
//! for each and promised to merge them, and then no commit could go to any of them: the answer names no PR, so
//! four cards asked where to push (real Claude, 12/30). The PRs are those of the question.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::CaptainMessage;
use regex::Regex;

use super::pr::spoken;
use super::pr_agreed::is_read;
use super::pr_changed::left_to_us;
use super::pr_red::tells_it_failed;
use crate::domains::captain::pr_words::names;

/// To mend it, and nothing else but the merge after that. "改一下首页" is about something of its own.
static MEND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\W*(?:(?:不|先别合|先不合|别合|嗯|好|好的|那|都|就|先|你|请|帮我|帮忙|把)[\s，,。]*)*(?:它们?|检查|测试|这[两三四几]个)?\s*",
        r"(?:改|修|弄)(?:一下|一改|一修|好|掉|对|过)*(?:它们?|检查|测试)?(?:了)?[\s，,]*",
        r"(?:(?:之?后|然后|等?(?:检查|测试)?(?:过了|绿了|通过了?)|再|就)[\s，,]*)*(?:合并?|进)?(?:吧|了|呗)?\W*$|",
        r"^\W*(?:(?:no|yes|ok|please|then|just)\W+)*(?:fix|repair|mend) (?:it|them|that|those|the (?:checks?|tests?))(?: first)?(?:,? (?:and |then )*merge(?: it| them)?)?\W*$",
    ))
    .ok()
});

/// They did it themselves: "改好了，合吧" let Quoll push into their PR (exploratory TQ179, 12/30).
static DONE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[改修弄][好过完掉]?了\s*(?:$|[，,。.！!])").ok());

/// What the person wrote from such an answer on, given before `made`, when the question told that the checks of the
/// PR at `url` had failed; and when that was. None when somebody else is to do it.
pub(super) fn mend_first(
    items: &[CaptainMessage],
    url: &str,
    made: &str,
) -> Option<(i64, Vec<String>)> {
    let answers = |(at, m): (usize, &CaptainMessage)| {
        let mends = MEND.as_ref().is_some_and(|re| re.is_match(&m.body))
            && DONE.as_ref().is_some_and(|re| !re.is_match(&m.body));
        let mut before = (items[..at].iter().rev()).take_while(|m| !spoken(m, items));
        let asks = |m: &CaptainMessage| m.body.contains(['?', '？']) && is_read(m, items);
        // The newest question: an older one is not what they answer.
        let asked = before.find(|m| asks(m));
        mends
            && spoken(m, items)
            && m.created_at.as_str() <= made
            && asked.is_some_and(|q| {
                names(&q.body, url, &BTreeSet::new()) && tells_it_failed(&q.body, url)
            })
    };
    let at = (0..items.len()).rev().find(|i| answers((*i, &items[*i])))?;
    let mine: Vec<_> = items[at..].iter().filter(|m| spoken(m, items)).collect();
    left_to_us(&mine)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/41";

    fn chat(rows: &[(&str, &str)]) -> Vec<CaptainMessage> {
        let row = |(i, (kind, body)): (usize, &(&str, &str))| {
            serde_json::from_value(json!({
                "id": format!("m_{i}"), "runId": "r_1", "turnId": format!("t_{i}"), "origin": "user",
                "kind": kind, "body": body, "createdAt": format!("2026-12-30T05:0{i}:00.000Z"),
            }))
            .unwrap()
        };
        rows.iter().enumerate().map(row).collect()
    }

    const MADE: &str = "2026-12-30T05:09:00.000Z";

    #[test]
    fn the_answer_is_of_the_prs_in_the_question() {
        let asked = format!(
            "夜校的 [#41]({URL}) 和 [#42]({}) 都还没合并：检查没通过（都是 `check`）。**照样合并吗？**",
            URL.replace("41", "42")
        );
        let news = "珠子店的 #7 **没有合并**：检查没通过，我这边还没有人在修。";
        let of = |answer: &str, later: &str, url: &str| {
            let rows = [
                ("user_text", "41 42 都合了吧"),
                ("assistant_text", asked.as_str()),
                ("assistant_text", news),
                ("user_text", answer),
                ("user_text", later),
            ];
            mend_first(&chat(&rows), url, MADE).is_some()
        };
        for yes in [
            "改一下再合",
            "修好再合",
            "先修一下检查，过了再合",
            "不，先改好",
            "fix them first, then merge",
        ] {
            assert!(of(yes, "43 也合了吧", URL), "{yes}");
        }
        assert!(!of("改一下再合", "43 也合了吧", &URL.replace("41", "7")));
        for no in [
            "合吧",
            "改一下首页",
            "我改一下再合",
            "不用改，合吧",
            "改一下 #42 再合",
            "改好了，合吧",
            "检查修好了",
        ] {
            assert!(!of(no, "好", URL), "{no}");
        }
        assert!(!of("改一下再合", "算了，我来改", URL));
        let early = chat(&[("assistant_text", &asked), ("user_text", "改一下再合")]);
        assert!(mend_first(&early, URL, "2026-12-30T05:00:30.000Z").is_none());
    }
}
