//! "改一下再合" to Quoll's question whether #289, #290 and #291 are merged although their checks failed. Quoll made a task
//! for each and promised to merge them, and then no commit could go to any of them: the answer names no PR, so
//! four cards asked where to push (real Claude, 12/30). The PRs are those of the question. Nor did "改一下再合"
//! below a message about #344 alone that asked nothing, or "349 检查没过吧，改一下，改好先给我看".

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::CaptainMessage;
use regex::Regex;

use super::pr::spoken;
use super::pr_agreed::is_read;
use super::pr_changed::left_to_us;
use super::pr_red::tells_it_failed;
use crate::domains::captain::pr_words::{names, urls};

/// To mend it, and nothing else but the merge after that. "改一下首页" is about something of its own.
static MEND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\W*(?:(?:不[\s，,。、！!]|先别合|先不合|别合|嗯|好|好的|那|都|就|先|你|请|帮我|帮忙|把)[\s，,。]*)*(?:它们?|检查|测试|这[两三四几]个)?\s*",
        r"(?:改|修|弄)(?:一?下|一改|一修|好|掉|对|过)*(?:它们?|检查|测试)?(?:了)?[\s，,]*",
        r"(?:(?:之?后|然后|等?(?:检查|测试)?(?:过了|绿了|通过了?)|再|就)[\s，,]*)*(?:合并?|进)?(?:吧|了|呗)?\W*$|",
        r"^\W*(?:(?:no|yes|ok|please|then|just)\W+)*(?:fix|repair|mend) (?:it|them|that|those|the (?:checks?|tests?))(?: first)?(?:,? (?:and |then )*merge(?: it| them)?)?\W*$",
    ))
    .ok()
});

/// Whether `text` says to mend it. What comes after may be of something else: "改吧。邮件那个是我说的，不用看 iPhone，直接交去检查"
/// (real Claude, 12/30), but not where it may hold up the push.
fn says_to_mend(text: &str) -> bool {
    let is_mend = |t: &str| MEND.as_ref().is_some_and(|re| re.is_match(t));
    let (first, rest) = text
        .split_once(['。', '；', ';', '！', '\n'])
        .unwrap_or((text, ""));
    is_mend(text) || is_mend(first) && !may_hold(rest)
}

/// "珠子店 553 改一下，改完直接推" cost a card, as the place stood before the number (real Claude, 12/31). Not "按照 41 改一下".
static PLACE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"^[\p{Han}&&[^不别没勿照按像跟学参仿同和与比先等停改修弄推合完好我他她你谁]]{2,6}的?\s*",
    )
    .ok()
});

/// "387 合吧，425 改吧" to a question about both: whether a clause of `text` says so of the PR at `url` by its number.
fn says_to_mend_it(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let plain = text.replace('#', "");
    let of_it = |clause: &str| {
        let clause = clause.trim();
        let place = PLACE.as_ref()?.find(clause).map_or(0, |m| m.end());
        let what = clause.get(place..)?.strip_prefix(number)?;
        let more = what.starts_with(|c: char| c.is_ascii_digit());
        (!more && MEND.as_ref()?.is_match(what)).then_some(())
    };
    let mut clauses = plain.split(['，', ',', '。', '；', ';', '！', '\n']);
    clauses.any(|c| of_it(c).is_some()) && !may_hold(&plain)
}

/// "别再问了" is about the asking, not about the push, and "改完直接推" wants the push (real Claude, 12/30).
fn may_hold(text: &str) -> bool {
    static ASKING: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?:别|不要|不用)(?:再|老)?(?:来)?问|(?:[改修弄][好完](?:了)?)?(?:就|直接)推")
            .ok()
    });
    let text = (ASKING.as_ref()).map_or(text.into(), |re| re.replace_all(text, " "));
    HELD.as_ref().is_none_or(|re| re.is_match(&text))
}

/// It may hold up the push, or say what else is to be mended and how.
static HELD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)别|不要|不能|不许|先|等|停|算了|推|#\d|\b(?:don['’]?t|not|wait|hold|push|first|stop)\b").ok()
});

/// They did it themselves: "改好了，合吧" let Quoll push into their PR (exploratory TQ179, 12/30).
static DONE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[改修弄][好过完掉]?了\s*(?:$|[，,。.！!])").ok());

/// "349 检查没过吧，改一下，改好先给我看", where the PR is "§": its checks run again only on commits that are pushed, and
/// what they want to see first is what goes into main.
static FAILED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\W*(?:(?:嗯|好|那|哦|啊|[^\s，,。#§不别]{1,6}的?)[\s，,]*)?§\s*的?\s*(?:检查|测试|ci)\s*(?:好像|是不是|又|都|还)?(?:(?:没有?|不)(?:通?过|绿)|挂|红|失败)了?[吧啊呢]?[\s，,。]+",
        r"(?:你|请|就|那|先|帮我|把它)*(?:改|修|弄)(?:一?下|一改|一修|好|掉)*(?:[\s，,]*(?:[改修弄]?[好完]了?|然?后|再|先)*(?:给我看(?:看|一下|一眼)?|让我看(?:看|一下|一眼)?|告诉我|合并?))?[吧了]?\W*$|",
        r"^\W*(?:the )?§(?:['’]s)? (?:checks?|tests?|ci) (?:has |have |is |are )?(?:failed|failing|fails?|red)\W+(?:(?:please|then|just|and|so)\W+)*(?:fix|repair|mend) (?:it|them|that)(?:\W+(?:and |then )*(?:show me(?: first)?|merge(?: it)?))?\W*$",
    ))
    .ok()
});

/// "481 改一下，改完直接推，别再问我" names the PR and wants the push, so it takes no word of Quoll's about its checks: they
/// said it twice, and then clicked (real Claude, 12/30).
fn wants_the_push(text: &str) -> bool {
    static PUSH: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"[改修弄][好完](?:了)?[\s，,]*(?:你|就|直接)*直接推(?:上去|过去|进去)?(?:吧|就行|就好)?\s*(?:$|[，,。.；;！!\n])").ok()
    });
    PUSH.as_ref().is_some_and(|re| re.is_match(text))
}

/// Whether `text` says that the checks of the PR at `url`, and of no other, failed and are to be mended.
fn mends_it(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let it = Regex::new(&format!(r"(?i)(?:\bpr\s*)?#?\b{number}(?-u:\b)")).ok();
    let marked = it.map(|r| r.replace_all(&text.replace(url, "§"), "§").into_owned());
    marked.is_some_and(|m| FAILED.as_ref().is_some_and(|re| re.is_match(&m)))
}

/// "445 改一下" names the PR itself, so it needs no question of which one: Quoll had said "它的检查会过不了", and asked on a
/// card, which is not in the chat (real Claude, 12/30).
fn told_of_checks(before: &[CaptainMessage], url: &str) -> bool {
    let of_checks = |l: &str| {
        ["检查", "测试", "check", "test"]
            .iter()
            .any(|w| l.contains(w))
    };
    let of_it = |l: &str| names(l, url, &BTreeSet::new()) && of_checks(l);
    (before.iter().filter(|m| is_read(m, before))).any(|m| m.body.lines().any(of_it))
}

fn is_all_it_names(text: &str, url: &str) -> bool {
    let all = urls(text);
    all.len() == 1 && all.contains(url)
}

/// What the person wrote from such an answer on, given before `made`, when the question told that the checks of the
/// PR at `url` had failed, or nothing was asked and the last they read is of that PR alone; and when that was. None
/// when somebody else is to do it.
pub(super) fn mend_first(
    items: &[CaptainMessage],
    url: &str,
    made: &str,
) -> Option<(i64, Vec<String>)> {
    let answers = |(at, m): (usize, &CaptainMessage)| {
        let by_number = says_to_mend_it(&m.body, url);
        let done = DONE.as_ref().is_none_or(|re| re.is_match(&m.body));
        let before = || {
            (items[..at].iter().rev())
                .take_while(|m| !spoken(m, items))
                .filter(|m| is_read(m, items))
        };
        // The newest question: an older one is not what they answer.
        let asked = before().find(|m| m.body.contains(['?', '？']));
        let of_it = match asked {
            Some(q) => names(&q.body, url, &BTreeSet::new()) && tells_it_failed(&q.body, url),
            None => (before().next()).is_some_and(|m| is_all_it_names(&m.body, url)),
        };
        spoken(m, items)
            && !done
            && m.created_at.as_str() <= made
            && (says_to_mend(&m.body) && of_it
                || by_number
                    && (of_it || wants_the_push(&m.body) || told_of_checks(&items[..at], url))
                || mends_it(&m.body, url))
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
            "改吧。邮件那个是我说的，不用看 iPhone，直接交去检查",
            "改吧。按钮那个我说了直接收尾，别再问了",
            "改下再合",
            "42 合吧，41 改吧",
            "#42 合吧，#41 修一下",
            "41 改一下，改完直接推，别再问我",
            "无关，我写错了。42 合吧，41 改吧",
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
            "不改",
            "不修",
            "改好了，合吧",
            "检查修好了",
            "改吧。先别推",
            "改吧。别再问了，先别推",
            "42 改吧，41 合吧",
            "41 改吧，先别推",
            "41 改吧，别直接推",
            "41 改一下首页",
            "412 改吧",
            "改一下首页。检查也看看",
            "改吧。我来改 41",
        ] {
            assert!(!of(no, "好", URL), "{no}");
        }
        assert!(!of("改一下再合", "算了，我来改", URL));
        let early = chat(&[("assistant_text", &asked), ("user_text", "改一下再合")]);
        assert!(mend_first(&early, URL, "2026-12-30T05:00:30.000Z").is_none());
    }

    fn after(told: &str, answer: &str, url: &str) -> bool {
        let rows = [("assistant_text", told), ("user_text", answer)];
        mend_first(&chat(&rows), url, MADE).is_some()
    }

    #[test]
    fn where_nothing_was_asked_it_is_the_one_pr_they_just_read_of() {
        let told =
            format!("珠子店 [#41]({URL}) 的检查还在跑，**现在还没合并**，通过后会自动合并。");
        assert!(after(&told, "改一下再合", URL));
        assert!(!after(&told, "改一下首页", URL));
        assert!(!after(&told, "改一下再合", &URL.replace("41", "42")));
        let two = format!("{told}\n[#42]({}) 也是。", URL.replace("41", "42"));
        assert!(!after(&two, "改一下再合", URL));
        let other = format!("{told}要合并 [#42]({}) 吗？", URL.replace("41", "42"));
        assert!(!after(&other, "改一下再合", URL));
    }

    #[test]
    fn a_number_needs_no_question() {
        let told = format!(
            "- 珠子店 [#41]({URL})：**还没合**，说明缺半句，检查会过不了；要不要补全，在「等你处理」里等你选"
        );
        assert!(after(&told, "41 改一下，改完直接推，别再问我", URL));
        assert!(!after(
            &told,
            "改一下，改完直接推",
            &URL.replace("41", "42")
        ));
        assert!(!after("好", "41 改一下", URL));
        let more = "41 改一下，改完直接推，别再问我。对了夜校人员页搜不到人那句改成 No one by that name，珠子店客户页标题后面带上有几个客户";
        assert!(after("好", more, URL));
        assert!(after("好", "41 修一下，修好了就直接推", URL));
        assert!(after("好", "珠子店 41 改一下，改完直接推，别再问我", URL));
        assert!(after(&told, "夜校的 41 改一下", URL));
        for no in [
            "42 改一下，改完直接推",
            "41 改一下，改完别直接推",
            "41 改一下，改完直接推到新 PR",
            "41 改一下，改完直接推吗？",
            "41 我改一下，改完直接推",
            "珠子店 42 改一下，改完直接推",
            "首页按照 41 改一下，改完直接推",
            "按照 41 改一下，改完直接推",
            "珠子店 41 先别改，改完直接推",
        ] {
            assert!(!after("好", no, URL), "{no}");
        }
        assert!(!after(&told, "41 改一下首页", URL));
    }

    #[test]
    fn checks_they_say_have_failed_are_mended_in_that_pr() {
        for yes in [
            "41 检查没过吧，改一下，改好先给我看",
            "41 检查没过吧，改下，改完先给我看一眼",
            "珠子店 41 检查没过，修一下",
            "#41 的测试挂了，你修好再合",
            "PR 41 的 CI 红了，改一下，好了告诉我",
            "#41's checks failed, please fix it and show me first",
        ] {
            assert!(after("好", yes, URL), "{yes}");
        }
        for no in [
            "41 检查没过吧？",
            "41 检查过了，改一下",
            "41 检查没过吧，我改一下",
            "41 检查没过，改一下首页",
            "42 检查没过，照 41 改一下",
            "41 检查没过，改好了",
            "41 检查没过，改一下，先别推",
            "41 检查没过，让 Mara 改一下",
        ] {
            assert!(!after("好", no, URL), "{no}");
        }
    }
}
