//! Whether the person asked for a PR from a branch that is no task's (`captain.openPr`): in their own
//! message or on a card about that branch, and which branch they mean. They named it, or pushed it with
//! Run from Quoll's message. In one of two tries a worker asked on a card for a PR they had asked for
//! already (real Claude, 12/29). A branch that was made and pushed after the order was made for it:
//! Quoll wrote one sentence, pushed it as asked, and then asked whether to open its PR (12/31).

use captain_core::{Ask, CaptainMessage, Core, Origin};
use captain_protocol::CaptainError;
use captain_protocol::ran::Ran;

use super::pr::{FRESH_MS, squeezed};
use super::pr::{row_of, spoken};
use super::pr_agreed::is_read;
use super::pr_green::since;
use super::push_agreed::{Look, Named, agreed, waiting};
use super::push_told::{NEWEST, as_read, unclear};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{says_open_pr, stops_push};

/// The branch a PR is asked for, and what else its repository has.
#[derive(Debug, Clone, Copy)]
pub(in crate::domains) struct Wanted<'a> {
    pub branch: &'a str,
    /// The repository's directory.
    pub repo: &'a str,
    /// The branch checked out there, which a bare `git push` sends.
    pub current: &'a str,
    /// Its branches, without the default one.
    pub all: &'a [String],
    /// When it was made and first pushed from here, `None` when it was on GitHub before.
    pub made_ms: Option<i64>,
}

/// Why nothing the person said opens a PR from that branch, `None` when their `words` do.
pub(in crate::domains) fn not_told_to_open(
    c: &Core,
    wanted: Wanted<'_>,
    words: &str,
    now_ms: i64,
    read: Option<&str>,
) -> Result<Option<&'static str>, CaptainError> {
    let (items, cards) = since(c)?;
    let no = refusal(&items, &cards, wanted, words, now_ms, read);
    if no.is_none() || words.trim().is_empty() {
        return Ok(no);
    }
    let named = |b: &String| Named {
        name: b.clone(),
        id: b.clone(),
        part: false,
    };
    let all: Vec<Named> = wanted.all.iter().map(named).collect();
    let look = Look {
        items: &items,
        open: &waiting(c)?,
        all: &all,
        id: wanted.branch,
        new_pr: true,
    };
    Ok(no.filter(|_| !agreed(&look, words, now_ms)))
}

/// `name` stands in `text` as a whole: not `fix/login` in `fix/login-page`.
pub(super) fn names(text: &str, name: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/');
    text.match_indices(name).any(|(at, _)| {
        let after = &text[at + name.len()..];
        // A full stop ends the sentence; one with more behind it is in a name.
        let goes_on = after
            .strip_prefix('.')
            .is_some_and(|rest| rest.starts_with(part));
        !text[..at].ends_with(part) && !after.starts_with(part) && !goes_on
    })
}

/// The branches of the repository that `command` pushed.
fn pushed<'a>(command: &str, w: Wanted<'a>) -> Vec<&'a str> {
    if !command.contains("push") {
        return Vec::new();
    }
    let named: Vec<&str> = (w.all.iter().map(String::as_str))
        .filter(|b| names(command, b))
        .collect();
    let dir = w.repo.rsplit('/').next().unwrap_or_default();
    // Without a name it is what is checked out, in the repository the command goes to.
    let there = command
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\'' | ';' | '&'))
        .any(|part| part == dir);
    if named.is_empty() && there && w.all.iter().any(|b| b == w.current) {
        return vec![w.current];
    }
    named
}

fn refusal(
    items: &[CaptainMessage],
    cards: &[Ask],
    w: Wanted<'_>,
    words: &str,
    now_ms: i64,
    read: Option<&str>,
) -> Option<&'static str> {
    let words = squeezed(words);
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= FRESH_MS);
    if words.is_empty() {
        return Some("--words is missing: the person's words that say so, copied");
    }
    let is_answer = |m: &CaptainMessage| cards.iter().any(|a| m.body.starts_with(&row_of(&a.id)));
    let typed: Vec<(&str, &str)> = (items.iter())
        .filter(|m| spoken(m, items) && !is_answer(m))
        .map(|m| (m.created_at.as_str(), m.body.as_str()))
        .collect();
    let answers: Vec<(&str, &str)> = (cards.iter())
        .filter(|a| a.closed_by.as_deref() == Some("user") && names(&a.body, w.branch))
        .filter_map(|a| Some((a.answered_at.as_deref()?, a.answer.as_deref()?)))
        .collect();
    let order = |said: &(&str, &str)| fresh(said.0) && squeezed(said.1).contains(&words);
    let plain = |said: &(&str, &str)| order(said) && says_open_pr(said.1);
    let newest = || typed.iter().rev().take(NEWEST);
    let on_card = answers.iter().copied().filter(plain).max();
    let in_chat = newest().copied().filter(plain).max();
    let theirs: Vec<(&str, &str)> = (newest().chain(&answers)).copied().filter(order).collect();
    let Some((at, said)) = on_card.max(in_chat).or_else(|| as_read(&theirs, read)) else {
        return Some(if theirs.is_empty() {
            "the person did not say this lately"
        } else {
            unclear(&theirs)
        });
    };
    let later = (typed.iter().chain(&answers)).any(|(t, text)| *t > at && stops_push(text));
    if later {
        return Some("the person said something against it afterwards");
    }
    if on_card.is_some_and(|(t, _)| t == at) || names(said, w.branch) {
        return None;
    }
    let other = |b: &&String| b.as_str() != w.branch;
    if w.all.iter().filter(other).any(|b| names(said, b)) {
        return Some("they asked for it from another branch");
    }
    // Not said with the order: the one they pushed or spoke of, when it is the only one.
    let ran: Vec<Ran> = (items.iter())
        .filter(|m| m.origin == Origin::System && fresh(&m.created_at))
        .filter_map(|m| Ran::read(&m.body))
        .filter(|r| r.exit_code == Some(0))
        .collect();
    let mut meant: Vec<&str> = ran.iter().flat_map(|r| pushed(&r.command, w)).collect();
    let spoken_of = |b: &&String| newest().any(|(t, text)| fresh(t) && names(text, b));
    meant.extend(w.all.iter().filter(spoken_of).map(String::as_str));
    if w.made_ms.zip(ms_from_iso(at)).is_some_and(|(m, t)| m >= t) {
        meant.push(w.branch);
    }
    if meant.is_empty() {
        meant = answered(items, at, w);
    }
    meant.sort_unstable();
    meant.dedup();
    match meant.as_slice() {
        [one] if *one == w.branch => None,
        [] | [_] => Some("they neither named this branch nor pushed it with Run"),
        _ => Some("they may mean another branch: they spoke of several, or pushed several"),
    }
}

/// The branches in what Quoll wrote last before the person's message of `at`: "shall I push
/// `tilde/headings` and open a draft PR?", "嗯，开吧" was read as a yes, and then asked again on a card,
/// as the person had not named the branch (real Claude, 1/1).
fn answered<'a>(items: &[CaptainMessage], at: &str, w: Wanted<'a>) -> Vec<&'a str> {
    let before = items.iter().filter(|m| m.created_at.as_str() < at);
    let mut last = before.filter(|m| spoken(m, items) || is_read(m, items));
    let Some(asked) = last.next_back().filter(|m| !spoken(m, items)) else {
        return Vec::new();
    };
    let named = w.all.iter().filter(|b| names(&asked.body, b));
    named.map(String::as_str).collect()
}

#[cfg(test)]
mod tests {
    use captain_core::CaptainMessageKind;

    use super::*;

    fn row(minute: u32, body: &str, origin: Origin) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{minute}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{minute}"),
            kind: CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin,
            ok: None,
            created_at: format!("2026-12-29T04:{minute:02}:00.000Z"),
        }
    }

    fn ran(minute: u32, command: &str, code: i64) -> CaptainMessage {
        let r = Ran {
            command: command.into(),
            exit_code: Some(code),
            output: "please also open a PR from fix/other".into(),
        };
        row(minute, &r.message(), Origin::System)
    }

    fn look(rows: &[CaptainMessage], branch: &str, words: &str) -> &'static str {
        look_made(rows, branch, words, None)
    }

    fn look_made(
        rows: &[CaptainMessage],
        branch: &str,
        words: &str,
        made: Option<&str>,
    ) -> &'static str {
        let all = ["fix/login".to_owned(), "fix/other".to_owned()];
        let w = Wanted {
            branch,
            repo: "/ws/app",
            current: "fix/login",
            all: &all,
            made_ms: made.and_then(ms_from_iso),
        };
        let now = ms_from_iso("2026-12-29T04:30:00.000Z").unwrap();
        refusal(rows, &[], w, words, now, None).unwrap_or("told")
    }

    #[test]
    fn the_branch_they_named() {
        let said = [row(1, "I've pushed fix/login, raise the PR", Origin::User)];
        assert_eq!(look(&said, "fix/login", "raise the PR"), "told");
        assert!(look(&said, "fix/other", "raise the PR").contains("another branch"));
        assert!(look(&said, "fix/log", "raise the PR").contains("another branch"));
        assert!(look(&said, "fix/login", "open it").contains("did not say"));
        let agent = [row(1, "raise the PR for fix/login", Origin::Agent)];
        assert!(look(&agent, "fix/login", "raise the PR").contains("did not say"));
        let held = [said[0].clone(), row(2, "wait, not yet", Origin::User)];
        assert!(look(&held, "fix/login", "raise the PR").contains("against it"));
    }

    #[test]
    fn the_branch_made_for_the_order() {
        let said = [row(5, "样品卡这句开个 PR", Origin::User)];
        let made = |rows: &[CaptainMessage], minute: u32| {
            let at = format!("2026-12-29T04:{minute:02}:00.000Z");
            look_made(rows, "fix/login", "样品卡这句开个 PR", Some(&at))
        };
        assert_eq!(made(&said, 6), "told");
        assert!(made(&said, 4).contains("neither named"));
        assert!(look(&said, "fix/login", "样品卡这句开个 PR").contains("neither named"));
        let two = [said[0].clone(), row(6, "fix/other is mine", Origin::User)];
        assert!(made(&two, 7).contains("several"));
        let held = [said[0].clone(), row(6, "wait, not yet", Origin::User)];
        assert!(made(&held, 7).contains("against it"));
    }

    #[test]
    fn the_branch_that_quoll_asked_about() {
        let asks = |minute: u32, body: &str| CaptainMessage {
            kind: CaptainMessageKind::AssistantText,
            ..row(minute, body, Origin::CaptainSay)
        };
        let yes = row(5, "嗯，开 PR 吧", Origin::User);
        let after = |before: &[CaptainMessage]| {
            let rows = [before, std::slice::from_ref(&yes)].concat();
            look(&rows, "fix/login", "嗯，开 PR 吧")
        };
        let q = asks(4, "要我把 `fix/login` 推到 GitHub，并开一个草稿 PR 吗？");
        assert_eq!(after(std::slice::from_ref(&q)), "told");
        assert!(after(&[asks(4, "`fix/other` 也要开 PR 吗？")]).contains("neither named"));
        assert!(after(&[asks(4, "`fix/login` 还是 `fix/other`？")]).contains("several"));
        // Something else came since.
        assert!(after(&[q.clone(), asks(4, "订单的事好了。")]).contains("neither named"));
        let word = row(4, "等等，别的先看", Origin::User);
        assert!(after(&[q, word]).contains("neither named"));
    }

    #[test]
    fn the_branch_they_pushed_with_run() {
        let words = "raise the PR then";
        let said = row(
            1,
            "give me the push command and raise the PR then",
            Origin::User,
        );
        let with = |r: CaptainMessage| [said.clone(), r];
        for push in [
            "cd /ws/app && git push -u origin fix/login",
            "git -C /ws/app push",
        ] {
            assert_eq!(
                look(&with(ran(2, push, 0)), "fix/login", words),
                "told",
                "{push}"
            );
        }
        for (r, branch) in [
            (ran(2, "git push origin fix/login", 1), "fix/login"),
            (ran(2, "git push origin fix/login", 0), "fix/other"),
            (ran(2, "cd /ws/site && git push", 0), "fix/login"),
            (ran(2, "ls fix/login", 0), "fix/login"),
        ] {
            assert!(look(&with(r), branch, words).contains("neither named"));
        }
        let two = [
            said.clone(),
            ran(2, "git push origin fix/login fix/other", 0),
        ];
        assert!(look(&two, "fix/login", words).contains("several"));
    }
}
