//! "#2 绿了就合", from the person's word until the checks have passed. The daemon keeps it: as one of the
//! person's newest messages it was gone after five more, or after any word about something else
//! (real Claude, 12/26). Whether what they wrote since is against it is `pr_words/since_green.rs`.

use std::path::Path;

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{Ask, CaptainMessage, Core};
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};

use super::Captain;
use super::pr::{Given, PrOrder, card_hint, row_of, spoken, squeezed};
use super::pr_beside::{answers_about_others, holds_by_bare_number, holds_more_than_asked};
use super::pr_list::LOOK_BACK;
use super::pr_when_done::answered;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, holds_another_number, holds_up, is_named, is_of_others, is_plain_hold, names,
    undoes_green, unlike_items, urls, with_sharp, without_others,
};
use crate::domains::sources::pr_checks::all_open;
use crate::domains::text::clip;
use crate::domains::verify::in_flight::InFlightFile;

/// Checks that take longer than this come back to another day's work.
const HOLDS_MS: i64 = 24 * 3_600_000;

/// What they said, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Kept {
    words: String,
    source: String,
    at_ms: i64,
    pub(super) solves: bool,
    /// They said nothing about conflicts, and the PR is Quoll's own.
    #[serde(default)]
    pub(super) unsaid: bool,
    /// It did not wait for the checks: a conflict was in the way (`pr_solved.rs`).
    #[serde(default)]
    at_once: bool,
}

impl Kept {
    /// What the person wrote in `m`, when it is no older than an order kept may be.
    pub(super) fn of(m: &CaptainMessage, now_ms: i64) -> Option<Self> {
        Self::to_solve((&m.id, &m.body, &m.created_at), now_ms)
    }

    /// The same of their click on the card `a`.
    pub(super) fn of_card(a: &Ask, now_ms: i64) -> Option<Self> {
        let said = (&*a.id, a.answer.as_deref()?, a.answered_at.as_deref()?);
        Self::to_solve(said, now_ms)
    }

    fn to_solve((source, words, at): (&str, &str, &str), now_ms: i64) -> Option<Self> {
        let at_ms = ms_from_iso(at).filter(|t| now_ms - t < HOLDS_MS)?;
        Some(Self {
            words: squeezed(words),
            source: source.to_owned(),
            at_ms,
            solves: true,
            unsaid: false,
            at_once: true,
        })
    }
}

/// An order kept for when the checks have passed, once they ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Due {
    /// The message or card it was given in.
    pub source: String,
    /// What they wrote since that holds something up, without a word that it is this PR.
    pub doubt: Option<String>,
}

/// By the address of the PR.
#[derive(Debug)]
pub(super) struct Green(InFlightFile<Kept>);

impl Green {
    pub(super) fn new(home: &Path) -> Self {
        let file = InFlightFile::named(home, "captain-merge-when-green.json");
        file.load();
        Self(file)
    }

    /// Whether it is a new one.
    pub(super) fn keep(&self, url: &str, given: &Given, words: &str) -> bool {
        let new = self.0.get(url).is_none_or(|k| k.source != given.source);
        self.0.update(|m| {
            m.retain(|_, k| given.at - k.at_ms < HOLDS_MS);
            let kept = Kept {
                words: squeezed(words),
                source: given.source.clone(),
                at_ms: given.at,
                solves: given.solves,
                unsaid: given.unsaid,
                at_once: given.condition.is_none(),
            };
            m.insert(url.to_owned(), kept);
        });
        new
    }

    pub(super) fn kept(&self, url: &str, now_ms: i64) -> Option<Kept> {
        self.0.get(url).filter(|k| now_ms - k.at_ms < HOLDS_MS)
    }

    /// Where the person gave the order kept for the PR `key` (`owner/repo#7`), unless they held it up
    /// since: "its checks have passed, do what they asked for" came after "#2 先别合" (real Claude,
    /// 12/28). "改一下再合" about another PR held three up for good, and nobody heard of it: 12/30.
    pub(super) fn due(&self, c: &Core, key: &str) -> Result<Option<Due>, CaptainError> {
        let Some(url) = address_of(key) else {
            return Ok(None);
        };
        let Some(kept) = self.0.get(&url) else {
            return Ok(None);
        };
        let (items, cards) = since(c)?;
        if !stands(&kept, &items, &cards) {
            return Ok(None);
        }
        let seen = all_open(c)?;
        let all = all_against(&kept, &url, (&items, &cards), &seen);
        let known = seen.into_iter().chain([url.clone()]).collect();
        let clear = |b: &Against| {
            let of_it = is_plain_hold(&b.words, &url) && !holds_another_number(&b.words, &url);
            b.clicked || of_it || names(&b.words, &url, &known)
        };
        Ok((!all.iter().any(clear)).then(|| Due {
            source: kept.source,
            doubt: all.into_iter().next_back().map(|b| b.words),
        }))
    }

    pub(super) fn source_of_url(&self, url: &str, now_ms: i64) -> Option<String> {
        self.kept(url, now_ms).map(|k| k.source)
    }

    /// Whether the order of `source` for the PR at `url` waits for the checks.
    pub(super) fn waits(&self, url: &str, source: &str) -> bool {
        (self.0.get(url)).is_some_and(|k| !k.at_once && k.source == source)
    }

    /// The words of an order that only a conflict held up, or what it took to solve it.
    pub(super) fn held_up(&self, url: &str, now_ms: i64) -> Option<(Kept, String)> {
        let kept = self.kept(url, now_ms).filter(|k| k.at_once)?;
        let words = kept.words.clone();
        Some((kept, words))
    }

    /// Whether an order for the PR `key` waits.
    pub(super) fn keeps(&self, key: &str, now_ms: i64) -> bool {
        address_of(key).is_some_and(|url| self.kept(&url, now_ms).is_some())
    }

    pub(super) fn over(&self, url: &str) {
        if self.0.get(url).is_some() {
            self.0.update(|m| {
                m.remove(url);
            });
        }
    }
}

fn address_of(key: &str) -> Option<String> {
    let (repo, number) = key.rsplit_once('#')?;
    Some(format!("https://github.com/{repo}/pull/{number}"))
}

/// What they said that is against an order, or may be.
struct Against {
    words: String,
    /// On a card.
    clicked: bool,
}

/// What the person wrote since that takes the order for the PR at `url` back, or may do so. `seen`: the PRs that
/// the sources have. One of the person's own that the chat had no link of was none, and "珠子店的 106 等我看过再合"
/// held up #105 (three of three, real Claude, 12/29).
fn all_against(
    kept: &Kept,
    url: &str,
    (items, cards): (&[CaptainMessage], &[Ask]),
    seen: &[String],
) -> Vec<Against> {
    let since = |at: &str| ms_from_iso(at).is_none_or(|t| t > kept.at_ms);
    let mut next = true;
    let mut found = Vec::new();
    let all = || items.iter().map(|m| m.body.as_str());
    let known = unlike_items(all().flat_map(urls).chain(seen.iter().cloned()), all());
    let typed = items
        .iter()
        .filter(|m| spoken(m, items) && m.id != kept.source && since(&m.created_at))
        .filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))));
    for m in typed {
        let of_this = without_others(&m.body, url, &known);
        let of_others = answers_about_others(items, m, url);
        if of_others && !holds_more_than_asked(&m.body) {
            next = false;
            continue;
        }
        if of_others
            || known.contains(url) && holds_by_bare_number(&m.body, url)
            || undoes_green(&with_sharp(&of_this, &known), url, next)
        {
            found.push(Against {
                words: m.body.clone(),
                clicked: false,
            });
        }
        next = false;
    }
    let later = cards
        .iter()
        .filter(|a| a.id != kept.source && a.answered_at.as_deref().is_some_and(since));
    found.extend(later.filter_map(|a| {
        let answer = a.answer.as_deref()?;
        let undone = if is_named(&a.body, url) {
            undoes_green(answer, url, false) || holds_up(answer)
        } else {
            !is_of_others(&a.body, url) && holds_up(answer)
        };
        undone.then(|| Against {
            words: answer.to_owned(),
            clicked: true,
        })
    }));
    found
}

/// The first of them.
fn against(
    kept: &Kept,
    url: &str,
    said: (&[CaptainMessage], &[Ask]),
    seen: &[String],
) -> Option<String> {
    let first = all_against(kept, url, said, seen).into_iter().next();
    first.map(|b| b.words)
}

/// What the person wrote after `kept`: their messages, and their answers to cards.
pub(super) fn said_after<'a>(
    kept: &Kept,
    items: &'a [CaptainMessage],
    cards: &'a [Ask],
) -> Vec<&'a str> {
    let later = |at: &str| ms_from_iso(at).is_none_or(|t| t > kept.at_ms);
    let typed = (items.iter())
        .filter(|m| spoken(m, items) && m.id != kept.source && later(&m.created_at))
        .filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))))
        .map(|m| m.body.as_str());
    let answers = (cards.iter())
        .filter(|a| a.id != kept.source && a.answered_at.as_deref().is_some_and(later))
        .filter_map(|a| a.answer.as_deref());
    typed.chain(answers).collect()
}

/// Whether the message that has the words can still be read and was not taken back, and everything
/// said since is there to look at.
fn stands(kept: &Kept, items: &[CaptainMessage], cards: &[Ask]) -> bool {
    items
        .iter()
        .any(|m| m.id == kept.source && spoken(m, items))
        || cards.iter().any(|a| a.id == kept.source)
            && items
                .first()
                .and_then(|m| ms_from_iso(&m.created_at))
                .is_some_and(|t| t <= kept.at_ms)
}

/// The chat since `kept` and the cards answered.
pub(super) fn since(c: &Core) -> Result<(Vec<CaptainMessage>, Vec<Ask>), CaptainError> {
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    Ok((page.items, answered(c)?))
}

/// Whether `kept` still stands, and nothing they wrote since is against it.
pub(super) fn unopposed(c: &Core, kept: &Kept, url: &str) -> Result<bool, CaptainError> {
    let (items, cards) = since(c)?;
    Ok(stands(kept, &items, &cards)
        && against(kept, url, (&items, &cards), &all_open(c)?).is_none())
}

impl Captain {
    /// The order kept for the PR of `p`, when `p` rests on its words. An error when they took it back.
    pub(super) fn kept_green(&self, p: &PrOrder) -> Result<Option<Given>, CaptainError> {
        let words = squeezed(&p.words);
        let fits = |k: &Kept| !words.is_empty() && k.words.contains(words.as_str());
        let kept = self.merge_green.kept(&p.url, self.rt.clock.now_ms());
        let Some(kept) = kept.filter(|k| p.action == Action::Merge && fits(k)) else {
            return Ok(None);
        };
        let ((items, cards), seen) = self.store.query(|c| Ok((since(c)?, all_open(c)?)))?;
        if !stands(&kept, &items, &cards) {
            return Ok(None);
        }
        if let Some(later) = against(&kept, &p.url, (&items, &cards), &seen) {
            let why = format!(
                "Not done: they wrote since: \"{}\".",
                clip(&squeezed(&later), 200)
            );
            return Err(CaptainError::new(ErrorCode::Forbidden, why).with_hint(card_hint(p)));
        }
        Ok(Some(Given {
            source: kept.source,
            at: kept.at_ms,
            solves: kept.solves,
            unsaid: kept.unsaid,
            condition: (!kept.at_once).then_some(kept.words),
            wish: None,
            as_told: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use captain_core::{CaptainMessageKind, Origin};
    use serde_json::json;

    use super::super::super::pr_words::keeps_off;
    use super::*;
    use crate::clock::iso_from_ms;

    const URL: &str = "https://github.com/acme/app/pull/2";
    const NOW: i64 = 1_800_000_000_000;

    fn typed(min: i64, body: &str) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{min}"),
            run_id: "r_1".into(),
            turn_id: "t".into(),
            origin: Origin::User,
            kind: CaptainMessageKind::UserText,
            body: body.into(),
            ok: None,
            created_at: iso_from_ms(NOW + min * 60_000),
        }
    }

    fn card(min: i64, body: &str, answer: &str) -> Ask {
        serde_json::from_value(json!({
            "id": "a_1", "author": "captain", "kind": "question", "body": body,
            "routeTo": "user", "state": "answered", "answer": answer, "closedBy": "user",
            "createdAt": iso_from_ms(NOW), "answeredAt": iso_from_ms(NOW + min * 60_000),
        }))
        .unwrap()
    }

    fn kept() -> Kept {
        Kept {
            words: "#2 绿了就合".into(),
            source: "m_0".into(),
            at_ms: NOW,
            solves: false,
            unsaid: false,
            at_once: false,
        }
    }

    #[test]
    fn it_outlives_any_talk_about_other_things() {
        let mut items = vec![typed(0, "#2 绿了就合")];
        items.extend((1..=9).map(|n| typed(n, "页脚的颜色改深一点")));
        assert_eq!(against(&kept(), URL, (&items, &[]), &[]), None);
        items.push(typed(10, "先别合"));
        items.push(typed(11, "谢谢"));
        let no = against(&kept(), URL, (&items, &[]), &[]);
        assert_eq!(no.as_deref(), Some("先别合"));
    }

    /// Real Claude, 12/29: the conflict of #92 was solved, the push refused, and a card asked again.
    #[test]
    fn what_holds_up_other_prs_leaves_it_as_it_is() {
        let url = |n: u32| format!("https://github.com/acme/app/pull/{n}");
        let list = [60, 88, 90, 92, 94].map(url).join(" ");
        let mut items = vec![
            typed(0, "91 92 93 都合了吧"),
            typed(1, &list),
            typed(2, "夜校的 88 我看过了，合。珠子店的 60 也合，90 先别合"),
            typed(3, "珠子店的 94 等我看过再合"),
            // The chat has no link of this one.
            typed(4, "珠子店的 140 等我看过再合"),
            typed(
                4,
                "珠子店的 140 你有什么要我定的，先问我，别等。问完接着帮我数一下 src 里有几个文件",
            ),
        ];
        let no = |items: &[CaptainMessage]| {
            assert!((items.iter()).all(|m| !keeps_off(&m.body, &url(92))));
            against(&kept(), &url(92), (items, &[]), &[url(140)])
        };
        assert_eq!(no(&items), None);
        items.push(typed(5, "94 先别合，92 也是"));
        assert!(no(&items).is_some());
    }

    /// Real Claude, 12/30: both waited on, though their checks had passed.
    #[test]
    fn an_answer_about_another_pr_leaves_it_as_it_is() {
        let link = |n: u32| format!("[#{n}](https://github.com/acme/app/pull/{n})");
        let undone = |asked: &str, answer: &str| {
            let mut q = typed(1, asked);
            q.id = "m_q".into();
            q.kind = CaptainMessageKind::AssistantText;
            let items = [typed(0, "#2 绿了就合"), q, typed(2, answer)];
            against(&kept(), URL, (&items, &[]), &[]).is_some()
        };
        // This one is in what it tells, and not in what it asks.
        let told = format!("- {}：通过后我就合并\n- {}：没合", link(2), link(3));
        let asked = format!("{told}\n\n#3 的检查没过，照样合并吗？");
        assert!(!undone(&asked, "改一下再合"));
        assert!(!undone(&asked, "等我看过再合"));
        assert!(undone(&asked, "先别合"));
        assert!(undone(&asked, "都等我看过再合"));
        assert!(undone(&format!("{} 照样合并吗？", link(2)), "改一下再合"));
        assert!(undone("要不要加目录？", "改一下再合"));
        assert!(undone(&told, "改一下再合"));
        // It names this one too, or all but the one asked about.
        for held in [
            "合吧，#2 等我看过再合",
            "3 合，2 等 Rosa 看过",
            "yes, but #2 waits for Rosa",
            "合吧，另外那个等我看过",
            "yes, leave the other one open",
            "就合这一个",
            "先停一下",
        ] {
            assert!(undone(&asked, held), "{held}");
        }
        for not in [
            "2 没问题，合",
            "3 合吧，2 照旧",
            "2 等检查过了就合",
            "改一下，别的照旧",
            "2 个测试没过，先修",
        ] {
            assert!(!undone(&asked, not), "{not}");
        }
    }

    #[test]
    fn a_card_answered_since_counts_by_what_it_asks() {
        let items = [typed(0, "#2 绿了就合")];
        let undone = |body: &str, answer: &str| {
            against(&kept(), URL, (&items, &[card(1, body, answer)]), &[]).is_some()
        };
        let other = "https://github.com/acme/app/pull/3";
        assert!(!undone("要不要加目录？", "加"));
        assert!(!undone(&format!("合并 {other} 吗？"), "先放着"));
        assert!(!undone(&format!("合并 {URL} 吗？"), "合并"));
        assert!(undone(&format!("合并 {URL} 吗？"), "先放着"));
        assert!(undone("要不要加目录？", "先别合"));
    }

    #[test]
    fn it_is_kept_through_a_restart_until_the_pr_is_merged() {
        let home = tempfile::tempdir().unwrap();
        let given = Given {
            source: "m_0".into(),
            at: NOW,
            solves: false,
            unsaid: false,
            condition: Some("#2 绿了就合".into()),
            wish: None,
            as_told: None,
        };
        assert!(Green::new(home.path()).keep(URL, &given, "#2  绿了就合"));
        let green = Green::new(home.path());
        assert!(!green.keep(URL, &given, "#2 绿了就合"));
        assert_eq!(green.0.get(URL), Some(kept()));
        green.over(URL);
        assert_eq!(Green::new(home.path()).0.get(URL), None);
    }

    #[test]
    fn a_message_that_was_taken_back_holds_nothing() {
        let mut items = vec![typed(0, "#2 绿了就合")];
        assert!(stands(&kept(), &items, &[]));
        let mut gone = typed(1, "recalled m_0 stopped");
        (gone.kind, gone.origin) = (CaptainMessageKind::Event, Origin::System);
        items.push(gone);
        assert!(!stands(&kept(), &items, &[]));
        assert!(!stands(&kept(), &items[1..], &[]));
    }
}
