//! "#2 绿了就合", from the person's word until the checks have passed. The daemon keeps it: as one of the
//! person's newest messages it was gone after five more, or after any word about something else
//! (real Claude, 12/26). Whether what they wrote since is against it is Quoll's to judge, and it is shown that.

use std::path::Path;

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{Ask, CaptainMessage, Core};
use captain_protocol::CaptainError;
use serde::{Deserialize, Serialize};

use super::pr::{Given, row_of, spoken, squeezed};
use super::pr_list::LOOK_BACK;
use super::pr_when_done::answered;
use crate::clock::ms_from_iso;
use crate::domains::text::clip;
use crate::domains::verify::in_flight::InFlightFile;

/// Checks that take longer than this come back to another day's work.
const HOLDS_MS: i64 = 24 * 3_600_000;
/// A colleague may be away over the weekend.
const HOLDS_FOR_APPROVAL_MS: i64 = 7 * HOLDS_MS;
/// How many of their later messages Quoll is shown, and how much of each.
const SINCE: usize = 8;
const SINCE_CHARS: usize = 200;

/// What they said, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Kept {
    words: String,
    source: String,
    at_ms: i64,
    /// It did not wait for the checks: a conflict was in the way (`pr_solved.rs`).
    #[serde(default)]
    at_once: bool,
    /// A colleague has to approve it first (`pr_rule.rs`).
    #[serde(default)]
    for_approval: bool,
}

impl Kept {
    fn holds(&self, now_ms: i64) -> bool {
        let limit = if self.for_approval {
            HOLDS_FOR_APPROVAL_MS
        } else {
            HOLDS_MS
        };
        now_ms - self.at_ms < limit
    }
}

/// An order kept for when the checks have passed, once they ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Due {
    /// The message or card it was given in.
    pub source: String,
    /// What they wrote since, a line each; empty when nothing.
    pub since: String,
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

    /// Whether it is a new one. Run again for the same PR, it goes on resting on the words it was first given in.
    pub(super) fn keep(&self, url: &str, given: &Given, words: &str, at_once: bool) -> bool {
        let old = self.kept(url, given.at);
        let new = old.is_none();
        let kept = old.unwrap_or_else(|| Kept {
            words: squeezed(words),
            source: given.source.clone(),
            at_ms: given.at,
            at_once,
            for_approval: false,
        });
        self.0.update(|m| {
            m.retain(|_, k| k.holds(given.at));
            m.insert(url.to_owned(), Kept { at_once, ..kept });
        });
        new
    }

    pub(super) fn kept(&self, url: &str, now_ms: i64) -> Option<Kept> {
        self.0.get(url).filter(|k| k.holds(now_ms))
    }

    /// The order kept for the PR at `url` waits for a colleague.
    pub(super) fn wait_for_approval(&self, url: &str) {
        self.0.update(|m| {
            if let Some(k) = m.get_mut(url) {
                k.for_approval = true;
            }
        });
    }

    /// The order kept for the PR `key` (`owner/repo#7`), with what the person wrote since: "its checks have
    /// passed, do what they asked for" came after "#2 先别合" (real Claude, 12/28).
    pub(super) fn due(&self, c: &Core, key: &str) -> Result<Option<Due>, CaptainError> {
        let Some(kept) = address_of(key).and_then(|url| self.0.get(&url)) else {
            return Ok(None);
        };
        let (items, cards) = since(c)?;
        Ok(stands(&kept, &items, &cards).then(|| Due {
            since: said_since(&kept, &items, &cards),
            source: kept.source,
        }))
    }

    /// Whether the order for the PR at `url` waits for the checks. Once one waited for a colleague, GitHub has
    /// looked at it with the rules of its repository: without checks there it has none.
    pub(super) fn waits(&self, url: &str) -> bool {
        self.0
            .get(url)
            .is_some_and(|k| !k.at_once && !k.for_approval)
    }

    /// The words of an order that only a conflict held up, and what they wrote since.
    pub(super) fn held_up(
        &self,
        c: &Core,
        url: &str,
        now_ms: i64,
    ) -> Result<Option<(String, String)>, CaptainError> {
        let Some(kept) = self.kept(url, now_ms).filter(|k| k.at_once) else {
            return Ok(None);
        };
        let (items, cards) = since(c)?;
        Ok(stands(&kept, &items, &cards).then(|| {
            let since = said_since(&kept, &items, &cards);
            (kept.words, since)
        }))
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

/// What the person wrote after `kept`, the newest of it: their messages, and their answers to cards.
fn said_since(kept: &Kept, items: &[CaptainMessage], cards: &[Ask]) -> String {
    let later = |at: &str| ms_from_iso(at).is_none_or(|t| t > kept.at_ms);
    let typed = (items.iter())
        .filter(|m| spoken(m, items) && m.id != kept.source && later(&m.created_at))
        .filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))))
        .map(|m| (m.created_at.as_str(), m.body.clone()));
    let clicked = cards.iter().filter_map(|a| {
        let (at, answer) = (a.answered_at.as_deref()?, a.answer.as_deref()?);
        let asked = clip(&squeezed(&a.body), SINCE_CHARS);
        (a.id != kept.source && later(at)).then(|| (at, format!("{answer} (to: {asked})")))
    });
    let mut all: Vec<(&str, String)> = typed.chain(clicked).collect();
    all.sort_by(|a, b| a.0.cmp(b.0));
    let newest = all.iter().skip(all.len().saturating_sub(SINCE));
    let lines = newest.map(|(_, w)| format!("- {}", clip(&squeezed(w), 2 * SINCE_CHARS)));
    lines.collect::<Vec<_>>().join("\n")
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

#[cfg(test)]
mod tests {
    use captain_core::{CaptainMessageKind, Origin};
    use serde_json::json;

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
            at_once: false,
            for_approval: false,
        }
    }

    #[test]
    fn what_they_wrote_since_is_shown_whatever_it_says() {
        let items = [
            typed(0, "#2 绿了就合"),
            typed(1, "先别合"),
            typed(2, "首页改一下"),
        ];
        let cards = [card(3, "Merge #3?", "Leave it")];
        assert_eq!(
            said_since(&kept(), &items, &cards),
            "- 先别合\n- 首页改一下\n- Leave it (to: Merge #3?)"
        );
        assert_eq!(said_since(&kept(), &items[..1], &[]), "");
        let many: Vec<_> = (0..20).map(|i| typed(i, &format!("n{i}"))).collect();
        let shown = said_since(&kept(), &many, &[]);
        assert!(
            shown.starts_with("- n12\n") && shown.ends_with("- n19"),
            "{shown}"
        );
    }

    #[test]
    fn it_is_kept_through_a_restart_until_the_pr_is_merged() {
        let home = tempfile::tempdir().unwrap();
        let given = Given {
            source: "m_0".into(),
            at: NOW,
        };
        assert!(Green::new(home.path()).keep(URL, &given, "#2  绿了就合", false));
        let green = Green::new(home.path());
        let again = Given {
            source: "m_9".into(),
            at: NOW + 60_000,
        };
        assert!(!green.keep(URL, &again, "谢谢", false), "the same order");
        assert_eq!(green.0.get(URL), Some(kept()));
        green.over(URL);
        assert_eq!(Green::new(home.path()).0.get(URL), None);
    }

    #[test]
    fn a_colleague_may_take_a_few_days() {
        let home = tempfile::tempdir().unwrap();
        let given = Given {
            source: "m_0".into(),
            at: NOW,
        };
        let green = Green::new(home.path());
        green.keep(URL, &given, "合了吧", false);
        let after = |days: i64| green.kept(URL, NOW + days * HOLDS_MS).is_some();
        assert!(!after(3));
        green.wait_for_approval(URL);
        assert!(after(3) && !after(7));
        assert!(!green.waits(URL), "the checks are GitHub's to judge then");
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
