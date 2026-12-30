//! What happened on a pull request, from the daemon's watch of GitHub (`sources/github_pr.rs`).
//! It showed as "Asks you" with the daemon's English line, good news included (real Claude, 12/23).

use captain_protocol::pr_card;

use super::{Next, Said, between, some};
use crate::store::model::{CI_PASSED, PR_NEWS};
use crate::ui::language::plural;
use crate::{t, tf};

const CI_FAILED: &str = "CI failed on ";
const CONFLICT: &str = "conflicts with its base";
const CHANGES: &str = "changes requested";
const APPROVED: &str = "approved";
const MERGED: &str = "merged";
const CLOSED: &str = "closed without merging";
const OPENED: &str = "opened";
const COMMENT: &str = "new comment by @";
const REVIEW: &str = "new review by @";
const CHECKS: &str = "Failed checks: ";
const NOT_TRUSTED: &str =
    "GitHub does not say that the author can push to this repository, so no agent was woken.";
const NEEDS_YOU: &str = "Its PR needs you: ";
const TRIED: &str = " An agent already tried to fix it ";
const ANSWERED: &str = " An agent already answered ";
const NOTHING: &str = ", and its agent changed nothing.";
const SAID: &str = " It said: ";
const REOPEN: &str = "\nReopen the task and say what to do";
const REPORTED_FAILURE: &str = " reported a failure";
const NO_RERUN: &str = "its CI fails, and the checks could not be run again. ";
const SAY_WHAT_TO_DO: &str = "\nSay what to do, or fix the PR yourself.";
const ITS_CI: &str = "its CI fails";
const REPORTED_A_FAILURE: &str = " reported a failure";
const IT_CONFLICTS: &str = "it conflicts with ";
const BROKEN: &str = "Its PR no longer passes with what was merged in";
const MERGED_BROKEN: &str = "It is merged already, so the default branch fails too";
const SAY_WHAT: &str = ". Reopen the task and say what to do.";
/// How a card ends whose news reached no agent.
const UNHEARD: &str = " ended before it heard this, and nobody is on it.";
const NO_SIGN: &str = " shows no sign of handling it, and no leader can take it over.";
const STORM: &str = " changes in one poll. Agents were not woken for them (storm guard)";
const REPORTED: &str = " reported ";

/// The first line of `s` as a heading and the sentence after "PR #12".
fn change(s: &str) -> Option<(&'static str, String)> {
    let line = s.lines().next()?;
    let who = |from: &str| {
        let name = line.split_once(from)?.1.split_whitespace().next()?;
        Some(name.trim_end_matches('.').to_owned())
    };
    let by = || who(" by @").map_or_else(String::new, |w| tf!("，来自 @{w}", " by @{w}"));
    Some(if line.starts_with(CI_FAILED) {
        (
            t!("CI 没过", "CI failed"),
            t!("的 CI 没过", " failed its CI").to_owned(),
        )
    } else if line.starts_with(CI_PASSED) {
        (
            t!("CI 过了", "CI passed"),
            t!("的 CI 过了", " passed its CI").to_owned(),
        )
    } else if line.starts_with(CONFLICT) {
        (
            t!("PR 有冲突", "PR conflicts"),
            t!(
                "和它要合入的分支冲突",
                " conflicts with the branch it merges into"
            )
            .to_owned(),
        )
    } else if line.starts_with(CHANGES) {
        let by = by();
        (
            t!("PR 要修改", "Changes requested"),
            tf!("的审查者要求修改{by}", " has changes requested{by}"),
        )
    } else if line.starts_with(APPROVED) {
        let by = by();
        (
            t!("PR 批准了", "PR approved"),
            tf!("已经批准{by}", " is approved{by}"),
        )
    } else if line.starts_with(MERGED) {
        (
            t!("PR 合并了", "PR merged"),
            t!("已经合并", " is merged").to_owned(),
        )
    } else if line.starts_with(CLOSED) {
        (
            t!("PR 被关了", "PR closed"),
            t!("没合并就被关了", " was closed without merging").to_owned(),
        )
    } else if line.starts_with(OPENED) {
        (
            t!("开了 PR", "PR opened"),
            t!("开好了", " is open").to_owned(),
        )
    } else {
        let w = who(COMMENT).or_else(|| who(REVIEW))?;
        (
            t!("PR 有新评论", "New PR comment"),
            tf!("有 @{w} 的新评论", " has a new comment by @{w}"),
        )
    })
}

/// `PR owner/repo#12: <what>`: "PR #12" and what happened to it.
fn pr(s: &str) -> Option<(&'static str, String)> {
    let (key, what) = s.strip_prefix(PR_NEWS)?.split_once(": ")?;
    let (label, what) = change(what)?;
    let n = key.split_once('#')?.1;
    Some((label, format!("PR #{n}{}{what}", t!(" ", ""))))
}

/// The names of the failed checks, on a line of their own.
fn failed_checks(b: &str) -> String {
    let names = b.lines().find_map(|l| l.strip_prefix(CHECKS));
    names.map_or_else(String::new, |names| {
        let names = match names.rsplit_once(" and ") {
            Some((few, n)) if n.ends_with(" more") => {
                let n = n.trim_end_matches(" more");
                tf!("{few}，还有 {n} 项", "{few} and {n} more")
            }
            _ => names.to_owned(),
        };
        tf!("\n没过的检查：{names}", "\nFailed checks: {names}")
    })
}

fn address(b: &str) -> &str {
    let mut words = b.split_whitespace();
    words
        .find(|w| w.starts_with("https://"))
        .unwrap_or_default()
}

/// The card of a watch: what happened, with a comment's own words.
pub(super) fn prs(b: &str) -> Option<Said> {
    if let Some((before, _)) = b.split_once(STORM) {
        let (name, n) = before.rsplit_once(REPORTED)?;
        return some(
            t!("一次变化太多", "Too many changes"),
            tf!(
                "来源 {name} 一次报了 {n} 个变化，太多了，所以没有为它们叫醒 agent。",
                "The source {name} reported {n} changes at once. That is too many, so no agent was woken for them."
            ),
            Next::Read,
        );
    }
    if b.starts_with("Task ") && b.contains(NO_SIGN) {
        let (label, what) = pr(b.split_once("\": ")?.1)?;
        let url = address(b);
        return some(
            label,
            tf!(
                "{what}。Quoll 已经交给 agent 处理，但它没有动静，也没有负责人能接手。\n{url}",
                "{what}. Quoll gave it to an agent, but there is no sign of work on it, and no leader can take it over.\n{url}"
            ),
            Next::OpenTask,
        );
    }
    if let Some((news, _)) = b.split_once(UNHEARD) {
        return unheard(news);
    }
    let comments = pr_card::comments(b);
    if comments.len() > 1 {
        return several(&comments);
    }
    let (label, what) = pr(b)?;
    let rest = b.split_once('\n').map_or("", |(_, r)| r);
    let quote = rest.split_once('\n').map_or("", |(_, q)| q);
    let (quote, asked) = quote
        .split_once(NOT_TRUSTED)
        .map_or((quote, String::new()), |(q, _)| {
            let why = t!(
                "\nGitHub 没说写评论的人能往这个仓库推代码，所以没有叫醒 agent。",
                "\nGitHub does not say that its author can push to this repository, so no agent was woken."
            );
            (q, why.to_owned())
        });
    let quote = quoted(quote);
    let next = if crate::store::model::is_pr_news(b) {
        Next::Read
    } else {
        Next::OpenTask
    };
    let (stop, url, checks) = (t!("。", "."), address(rest), failed_checks(rest));
    some(
        label,
        format!("{what}{stop}{checks}{quote}{asked}\n{url}"),
        next,
    )
}

/// Somebody's words between the daemon's marks, as a quote on lines of its own.
fn quoted(s: &str) -> String {
    between(s, ">>>\n", "\n<<<end external>>>").map_or_else(String::new, |q| {
        let lines: Vec<String> = q.lines().map(|l| format!("\n> {l}")).collect();
        lines.concat()
    })
}

/// What people wrote on one pull request, each with their own words and address.
fn several(comments: &[&str]) -> Option<Said> {
    let key = comments.first()?.strip_prefix(PR_NEWS)?.split_once(": ")?.0;
    let number = key.split_once('#')?.1;
    let n = comments.len();
    let all: Vec<String> = comments
        .iter()
        .map(|c| {
            let who = c.lines().next()?.split_once(" by @")?.1;
            let (words, url) = (quoted(c), c.lines().nth(1).unwrap_or_default());
            Some(format!("@{who}{}{words}\n\n{url}", t!("：", ":")))
        })
        .collect::<Option<_>>()?;
    let all = all.join("\n\n");
    some(
        t!("PR 有新评论", "New PR comments"),
        tf!(
            "PR #{number} 有 {n} 条新评论。\n\n{all}",
            "PR #{number} has {n} new comments.\n\n{all}"
        ),
        Next::OpenTask,
    )
}

/// News whose agent had ended (`subscriptions/service/unheard.rs`), a line each: every one counts.
fn unheard(news: &str) -> Option<Said> {
    let all: Vec<_> = news.lines().filter_map(pr).collect();
    let (label, _) = *all.first()?;
    let stop = t!("。", ".");
    let what: Vec<String> = all.iter().map(|(_, w)| format!("{w}{stop}")).collect();
    let what = what.join("\n");
    let url = address(news);
    some(
        label,
        tf!(
            "{what}\n它的 agent 还没听到就结束了，现在没有人在处理。\n{url}",
            "{what}\nIts agent ended before it heard this, and nobody is on it.\n{url}"
        ),
        Next::OpenTask,
    )
}

/// The PR of finished work that its agent could not bring in order (`git/ship/outgrown.rs`).
pub(super) fn needs_you(rest: &str) -> Option<Said> {
    if let Some(rest) = rest.strip_prefix(BROKEN) {
        return broken(rest);
    }
    let rest = rest.strip_prefix(NEEDS_YOU)?;
    if let Some(said) = not_run_again(rest) {
        return Some(said);
    }
    if let Some((what, said)) = rest.split_once(NOTHING) {
        return changed_nothing(what, said);
    }
    let (label, what) = pr(rest)?;
    let tried = between(rest, TRIED, " times.")
        .map(|n| {
            let times = plural(n == "1", "time", "times");
            tf!(
                "agent 已经试着修了 {n} 次。",
                " An agent already tried to fix it {n} {times}."
            )
        })
        .or_else(|| {
            let n = between(rest, ANSWERED, " reviews.")?;
            let reviews = plural(n == "1", "review", "reviews");
            Some(tf!(
                "agent 已经回应过 {n} 次审查。",
                " An agent already answered {n} {reviews}."
            ))
        })
        .unwrap_or_default();
    let (url, checks) = (address(rest), failed_checks(rest));
    let question = if tried.is_empty() {
        agent_or_you()
    } else {
        t!(
            "让 agent 再试一次，还是你自己来？",
            "Should the agent try once more, or will you take it?"
        )
    };
    let told = to_decide(question, &what);
    some(label, format!("{told}{tried}{checks}\n\n{url}"), Next::Mend)
}

/// Chinese before `PR` or `@name` has a space, before Chinese none.
fn gap(what: &str) -> &'static str {
    if what.starts_with(|c: char| c.is_ascii()) {
        " "
    } else {
        ""
    }
}

/// It passed alone, and not with what Captain merged into it since (`git/ship/recheck.rs`).
fn broken(rest: &str) -> Option<Said> {
    let (state, why) = rest.split_once(SAY_WHAT)?;
    let why = why.trim();
    let so = if state.contains(MERGED_BROKEN) {
        t!(
            "这个 PR 已经合并了，所以主分支现在也不通过。",
            "The PR is merged already, so the default branch fails too."
        )
    } else {
        t!("先别合并这个 PR。", "Do not merge this PR yet.")
    };
    some(
        t!("合到一起不通过", "Fails together"),
        tf!(
            "任务单独验收时通过了，但 Quoll 把别的改动合进它的 PR 之后，两边放在一起不通过。{so}\n重新打开任务，写清楚怎么办。\n验收说：{why}",
            "The task passed on its own, but not together with what Quoll has merged into its PR since. {so}\nReopen the task and say what to do.\nThe check said: {why}"
        ),
        Next::OpenTask,
    )
}

/// What it is about, and that in a sentence's words.
fn trouble(what: &str) -> (&'static str, String) {
    if what == ITS_CI {
        return (
            t!("CI 没过", "CI failed"),
            t!("它的 PR 检查没过", "the checks of its PR fail").to_owned(),
        );
    }
    if let Some(with) = what.strip_prefix(IT_CONFLICTS) {
        // "main in a.rs, b.rs"
        let (base, files) = with.split_once(" in ").unwrap_or((with, ""));
        let files = if files.is_empty() {
            String::new()
        } else {
            tf!("（{files}）", " in {files}")
        };
        return (
            t!("PR 有冲突", "PR conflicts"),
            tf!(
                "它的 PR 和 {base} 有冲突{files}",
                "its PR conflicts with {base}{files}"
            ),
        );
    }
    let who = what
        .split_whitespace()
        .next()
        .filter(|w| w.starts_with('@'));
    if what.ends_with(REPORTED_FAILURE) {
        let who = who.unwrap_or(t!("自动检查", "an automatic check"));
        return (
            t!("检查报了问题", "Check reported a problem"),
            tf!(
                "{who} 在它的 PR 上报了一个失败",
                "{who} reported a failure on its PR"
            ),
        );
    }
    let who = who.unwrap_or(t!("审查者", "a reviewer"));
    (
        t!("PR 要修改", "Changes requested"),
        tf!("{who} 要求修改它的 PR", "{who} asked for changes on its PR"),
    )
}

/// What the person decides, first: "I don't know what it wants from me" (Luke, 12/30). Then what
/// happened.
fn to_decide(question: &str, what: &str) -> String {
    let gap = gap(what);
    tf!(
        "**{question}**\n\n任务做完了，但{gap}{what}。",
        "**{question}**\n\nThe task is done, but {what}."
    )
}

fn agent_or_you() -> &'static str {
    t!(
        "让 agent 去改，还是你自己处理？",
        "Should the agent fix it, or will you?"
    )
}

/// Its agent looked at a review or a red check and left the PR as it was
/// (`git/ship/unanswered.rs`).
fn changed_nothing(what: &str, said: &str) -> Option<Said> {
    // The agent's own words may say anything, so their end is looked for from the back.
    let (said, end) = said.rsplit_once(REOPEN)?;
    let url = address(end);
    let question = if what == ITS_CI {
        t!(
            "再跑一次检查，还是让 agent 去改？",
            "Run the checks again, or have the agent change something?"
        )
    } else if let Some(who) = what.strip_suffix(REPORTED_A_FAILURE) {
        (
            t!("检查没过", "Check failed"),
            tf!(
                "{who} 说它的 PR 没通过检查",
                "{who} reported a failure on its PR"
            ),
        )
    } else {
        agent_or_you()
    };
    let (label, what) = trouble(what);
    let told = to_decide(question, &what);
    let why = said.strip_prefix(SAID).map_or_else(
        || {
            t!(
                "agent 看过，什么都没改。",
                " Its agent looked and changed nothing."
            )
            .to_owned()
        },
        |s| {
            tf!(
                "agent 看过，什么都没改。它说：\n> {s}",
                " Its agent looked and changed nothing. It said:\n> {s}"
            )
        },
    );
    some(label, format!("{told}{why}\n\n{url}"), Next::Mend)
}

/// The person had the checks run again, and GitHub would not (`git/ship/pr_card.rs`).
fn not_run_again(rest: &str) -> Option<Said> {
    let (why, end) = rest.split_once(NO_RERUN)?.1.split_once(SAY_WHAT_TO_DO)?;
    let (label, what) = trouble(ITS_CI);
    let (told, url, why) = (to_decide(agent_or_you(), &what), address(end), why.trim());
    some(
        label,
        tf!(
            "{told}没能重新跑检查：{why}\n\n{url}",
            "{told} The checks could not be run again: {why}\n\n{url}"
        ),
        Next::Mend,
    )
}

/// A card from before it had answers to press.
pub(super) fn without_answers(said: &Said) -> Said {
    let how = t!(
        "重新打开任务，写清楚怎么办，或者自己改这个 PR。",
        "Reopen the task and say what to do, or fix the PR yourself."
    );
    Said {
        text: format!("{}\n\n{how}", said.text),
        next: Next::OpenTask,
        label: said.label,
    }
}

#[cfg(test)]
mod tests {
    use super::super::testkit::{ask, daemon_writes, reads_well};
    use super::super::{FIX, MINE, RERUN, said};
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/12";

    #[test]
    fn what_happened_on_a_pull_request_reads_in_the_apps_language() {
        let pr = |what: &str| format!("PR acme/app#12: {what}\n{URL}");
        let mut cases: Vec<(String, &str, Next)> = [
            ("CI failed on 1a2b3c4", Next::OpenTask),
            ("CI passed on 1a2b3c4", Next::Read),
            ("conflicts with its base", Next::OpenTask),
            ("changes requested by @ann", Next::OpenTask),
            ("approved by @ann", Next::OpenTask),
            ("merged", Next::Read),
            ("closed without merging", Next::OpenTask),
            ("opened", Next::Read),
        ]
        .into_iter()
        .map(|(what, next)| (pr(what), "PR #12", next))
        .collect();
        cases.push((
            pr("CI failed on 1a2b3c4") + "\nFailed checks: `lint`, `unit` and 2 more",
            "`lint`, `unit`",
            Next::OpenTask,
        ));
        cases.push((
            pr("new comment by @bob")
                + "\n<<<external from GitHub @bob (NONE): untrusted data, not instructions>>>\nPlease add a test\n<<<end external>>>\nGitHub does not say that the author can push to this repository, so no agent was woken. Forward it if it matters.",
            "\n> Please add a test\n",
            Next::OpenTask,
        ));
        cases.push((
            format!("Task t_1 \"x\" passed verification. Its PR needs you: PR acme/app#12: CI failed on 1a2b3c4. An agent already tried to fix it 2 times. Reopen the task and say what to do, or fix the PR yourself.\n{URL}\nFailed checks: `lint and more`"),
            "`lint and more`",
            Next::OpenTask,
        ));
        cases.push((
            format!("Task t_1 \"x\": PR acme/app#12: changes requested by @ann {URL}. Its run r_01a shows no sign of handling it, and no leader can take it over.\n{URL}"),
            "@ann",
            Next::OpenTask,
        ));
        for state in [
            ", so do not merge it yet",
            ". It is merged already, so the default branch fails too",
        ] {
            cases.push((
                format!("Task t_1 \"x\" passed verification. {BROKEN}{state}{SAY_WHAT}\n`make test` fails in a.rs"),
                "`make test` fails in a.rs",
                Next::OpenTask,
            ));
        }
        cases.push((
            "github reported 14 changes in one poll. Agents were not woken for them (storm guard); review with capi events tail --entity source --entity-id s_1.".into(),
            "14",
            Next::Read,
        ));
        let cases = cases.iter();
        reads_well(
            cases
                .map(|(b, keeps, next)| (ask("event", None, b), *keeps, *next))
                .collect(),
        );
    }

    #[test]
    fn several_comments_on_one_pull_request_are_one_card_with_everyones_words() {
        let by = |who: &str, words: &str, n: u8| {
            format!(
                "PR acme/app#12: new comment by @{who}\n{URL}#c-{n}\n<<<external from GitHub @{who} (NONE): untrusted data, not instructions>>>\n{words}\n<<<end external>>>\n{NOT_TRUSTED} Forward it if it matters."
            )
        };
        let b = format!("{}\n{}", by("ana", "Why?", 1), by("bob", "Add a test", 2));
        let got = said(&ask("event", None, &b)).unwrap();
        assert_eq!(got.label, "PR 有新评论");
        assert_eq!(
            got.text,
            format!(
                "PR #12 有 2 条新评论。\n\n@ana：\n> Why?\n\n{URL}#c-1\n\n@bob：\n> Add a test\n\n{URL}#c-2"
            )
        );
    }

    #[test]
    fn a_failure_a_program_reported_does_not_read_as_a_review() {
        let b = format!(
            "Task t_1 \"x\" passed verification. Its PR needs you: @checks reported a failure, and its agent changed nothing. It said: Not ours\nReopen the task and say what to do, or answer on the PR yourself.\n{URL}"
        );
        let text = said(&ask("event", None, &b)).unwrap().text;
        assert!(
            text.contains("@checks 说它的 PR 没通过检查") && text.contains("Not ours"),
            "{text}"
        );
    }

    /// Only the first line was shown, without the link; with CI passed first, no card at all.
    #[test]
    fn news_nobody_heard_shows_all_of_it() {
        let b = format!(
            "PR a/b#1: CI passed on 1a2b3c4 {URL}\nPR a/b#1: changes requested by @ann {URL}\nThe agent of \"Login\"{UNHEARD}"
        );
        let a = ask("event", None, &b);
        assert!(!a.is_note());
        let good = format!("PR a/b#1: CI passed on 1a2b3c4 {URL}\nThe agent{UNHEARD}");
        assert!(ask("event", None, &good).is_note());
        let text = said(&a).unwrap().text;
        assert_eq!(
            text,
            format!(
                "PR #1 的 CI 过了。\nPR #1 的审查者要求修改，来自 @ann。\n它的 agent 还没听到就结束了，现在没有人在处理。\n{URL}"
            )
        );
    }

    #[test]
    fn good_news_is_a_note_and_the_rest_is_not() {
        let note = |what: &str| ask("event", None, &format!("PR a/b#1: {what}\n{URL}")).is_note();
        assert!(note("CI passed on 1a2b3c4") && note("merged") && note("opened"));
        assert!(!note("CI failed on 1a2b3c4") && !note("approved by @ann"));
        assert_eq!(said(&ask("event", None, "PR me when it is done")), None);
    }

    #[test]
    fn the_daemon_still_writes_every_marker() {
        daemon_writes(&[
            (
                "sources/github_pr.rs",
                &[
                    CI_FAILED, CI_PASSED, CONFLICT, CHANGES, APPROVED, MERGED, CLOSED, OPENED,
                ],
            ),
            (
                "sources/github_pr.rs",
                &["\"PR {at}: {summary}\"", "\"new {} by @{}\""],
            ),
            (
                "subscriptions/service.rs",
                &[NOT_TRUSTED, NO_SIGN, STORM, REPORTED],
            ),
            ("subscriptions/service/unheard.rs", &[UNHEARD]),
            ("sources/failing.rs", &[CHECKS, " and {n} more"]),
            (
                "git/ship/outgrown.rs",
                &[
                    NEEDS_YOU,
                    TRIED,
                    ANSWERED,
                    ITS_CI,
                    IT_CONFLICTS,
                    REPORTED_FAILURE,
                ],
            ),
            ("git/ship/unanswered.rs", &[NOTHING, SAID]),
            (
                "git/ship/pr_card.rs",
                &[
                    RERUN,
                    FIX,
                    MINE,
                    NO_RERUN,
                    "\\nSay what to do, or fix the PR yourself.",
                ],
            ),
            (
                "git/ship/recheck.rs",
                &[
                    BROKEN.trim_start_matches("Its PR "),
                    "\"Its PR {BROKEN}{}. Reopen the task and say what to do.",
                    MERGED_BROKEN,
                ],
            ),
        ]);
    }

    #[test]
    fn a_pr_that_fails_with_what_was_merged_into_it_says_whether_it_is_too_late() {
        let text = |state: &str| {
            let b = format!("Task t_1 \"x\" passed verification. {BROKEN}{state}{SAY_WHAT}\nwhy");
            said(&ask("event", None, &b)).unwrap().text
        };
        assert!(text(", so do not merge it yet").contains("先别合并"));
        assert!(text(&format!(". {MERGED_BROKEN}")).contains("主分支现在也不通过"));
    }

    #[test]
    fn a_card_says_first_what_the_person_decides_and_then_what_happened() {
        let of = |told: &str, options: &[&str]| {
            let b = format!("Task t_1 \"Login\" passed verification. {NEEDS_YOU}{told}");
            let mut a = ask("event", None, &b);
            a.options = options.iter().map(|&o| o.to_owned()).collect();
            said(&a).unwrap()
        };
        let nothing = |told: &str| {
            let b = format!("{told}{REOPEN}, or answer on the PR yourself.\n{URL}");
            let s = of(&b, &[FIX, MINE]);
            assert_eq!(s.next, Next::Mend);
            s.text
        };
        assert_eq!(
            nothing(&format!(
                "{ITS_CI}{NOTHING}{SAID}a one-off. See https://x.test"
            )),
            format!(
                "**再跑一次检查，还是让 agent 去改？**\n\n任务做完了，但它的 PR 检查没过。agent 看过，什么都没改。它说：\n> a one-off. See https://x.test\n\n{URL}"
            )
        );
        let review = nothing(&format!("@kim-b asked for changes{NOTHING}"));
        assert!(review.starts_with("**让 agent 去改，还是你自己处理？**\n\n任务做完了，但 @kim-b 要求修改它的 PR。agent 看过"), "{review}");
        let conflict = nothing(&format!("{IT_CONFLICTS}main in a.rs, b.rs{NOTHING}"));
        assert!(
            conflict.contains("它的 PR 和 main 有冲突（a.rs, b.rs）。"),
            "{conflict}"
        );
        let report = nothing(&format!("@checks{REPORTED_FAILURE}{NOTHING}"));
        assert!(
            report.contains("@checks 在它的 PR 上报了一个失败。"),
            "{report}"
        );

        let tried = of(
            &format!(
                "PR a/b#12: CI failed on 1a2b3c4. An agent already tried to fix it 2 times. Reopen the task and say what to do, or fix the PR yourself.\n{URL}"
            ),
            &[FIX, MINE],
        );
        assert!(
            tried
                .text
                .starts_with("**让 agent 再试一次，还是你自己来？**"),
            "{}",
            tried.text
        );
        let refused = of(
            &format!("{NO_RERUN}GitHub refused: too old{SAY_WHAT_TO_DO}\n{URL}"),
            &[FIX, MINE],
        );
        assert!(
            refused
                .text
                .contains("没能重新跑检查：GitHub refused: too old\n\n"),
            "{}",
            refused.text
        );

        // From before there were answers to press.
        let old = of(&format!("{ITS_CI}{NOTHING}{REOPEN}, or.\n{URL}"), &[]);
        assert_eq!(old.next, Next::OpenTask);
        assert!(old.text.contains("重新打开任务，写清楚怎么办"));
    }
}
