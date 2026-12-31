//! Words to be posted that wait on a card, and the person who says "post it" in the chat instead of
//! clicking (`pr_words/agreed.rs`).

use captain_core::domains::asks::DismissParams;
use captain_core::{
    Ask, AskKind, AskListParams, AskState, CaptainMessage, CaptainMessageKind, Origin,
};
use captain_protocol::CaptainError;

use super::Captain;
use super::pr::{DONE, FRESH_MS, PrOrder, spoken, squeezed};
use super::pr_list::PR_LIST;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, about, agrees_in_chat, agrees_to, is_aside, offers, offers_to_do, only_merges, urls,
};
use crate::domains::subscriptions::answered::close_answered;

/// Whether the person reads `m`, which Quoll wrote. Told of news, it speaks with `capi captain say`
/// and then ends the turn with "ok": the chat leaves that out, and here it stood between a draft and
/// the "post it" to it (real Claude, 12/26). What it answers to a message that came meanwhile is
/// for the person all the same: that draft was refused too. As `views/captain/quiet.rs` has it.
pub(super) fn is_read(m: &CaptainMessage, items: &[CaptainMessage]) -> bool {
    let of_news = !matches!(m.origin, Origin::User | Origin::CaptainSay);
    let told = |i: &CaptainMessage| i.origin == Origin::CaptainSay && i.turn_id == m.turn_id;
    let words = m.body.trim().trim_end_matches(['.', '。', '!', '！']);
    let closes = [
        "ok",
        "okay",
        "noted",
        "好",
        "好的",
        "收到",
        "知道了",
        "明白",
    ]
    .iter()
    .any(|w| words.eq_ignore_ascii_case(w));
    // What came since the news and before this.
    let since = items
        .iter()
        .skip_while(|i| i.turn_id != m.turn_id)
        .take_while(|i| i.id != m.id);
    let hidden = || items.iter().any(told) && !since.into_iter().any(|i| spoken(i, items));
    m.kind == CaptainMessageKind::AssistantText && !(of_news && (closes || hidden()))
}

/// Whether `m` is a list of PRs that asks nothing and shows no words of its own. The list renews
/// itself with the news, also between a draft and the "嗯，就这么发吧" to it, which was refused then
/// (real Claude, 12/26).
fn is_mere_list(m: &CaptainMessage, items: &[CaptainMessage]) -> bool {
    let row = format!("{PR_LIST}{} ", m.id);
    let of_list =
        |i: &CaptainMessage| i.kind == CaptainMessageKind::Event && i.body.starts_with(&row);
    items.iter().any(of_list)
        && !m.body.contains(['?', '？'])
        && !m.body.lines().any(|l| l.trim_start().starts_with('>'))
        && !offers(&m.body)
}

/// What Quoll wrote right before `said`, words about the PR at `url`: its news of something else is none.
pub(super) fn shown_before<'a>(
    items: &'a [CaptainMessage],
    said: &CaptainMessage,
    url: &str,
) -> Option<&'a CaptainMessage> {
    items
        .iter()
        .rev()
        .skip_while(|m| m.id != said.id)
        .skip(1)
        .find(|m| {
            let aside = || is_mere_list(m, items) || is_aside(&m.body, &said.body, url);
            spoken(m, items) || (is_read(m, items) && !aside())
        })
        .filter(|m| m.kind == CaptainMessageKind::AssistantText)
}

/// The person's newest message, when it says to post what Quoll showed right before it, or one of the
/// `open` cards shows, and that is what `p` posts.
pub(super) fn agreed(
    items: &[CaptainMessage],
    open: &[Ask],
    p: &PrOrder,
    now_ms: i64,
) -> Option<String> {
    let text = p.text.as_deref().filter(|_| p.action == Action::Comment)?;
    let said = items.iter().rfind(|m| spoken(m, items))?;
    let words = squeezed(&p.words);
    let fresh = ms_from_iso(&said.created_at).is_some_and(|t| now_ms - t <= FRESH_MS);
    if !fresh || words.is_empty() || !squeezed(&said.body).contains(&words) {
        return None;
    }
    let known = items.iter().flat_map(|m| urls(&m.body)).collect();
    let row = format!("{DONE}{} {} {}", p.action.name(), p.url, said.id);
    let last = shown_before(items, said, &p.url);
    if last.is_some_and(|m| agrees_in_chat(&said.body, &m.body, &p.url, text, &known))
        && !items.iter().any(|m| m.body == row)
    {
        return Some(said.id.clone());
    }
    // One made after their words is not what they agreed to.
    let seen = |a: &&Ask| a.author == "captain" && a.created_at < said.created_at;
    let (mine, others): (Vec<&Ask>, Vec<&Ask>) =
        (open.iter().filter(seen)).partition(|a| about(&a.body, &p.url, text).is_some());
    let shown = about(&mine.first()?.body, &p.url, text)?;
    // A card about a merge has nothing to post (real Claude, 12/26).
    let others = others.iter().map(|a| a.body.as_str());
    let others: Vec<&str> = others.filter(|c| !only_merges(c)).collect();
    agrees_to(&said.body, &shown, &p.url, &others).then(|| said.id.clone())
}

impl Captain {
    pub(super) fn open_cards(&self) -> Result<Vec<Ask>, CaptainError> {
        self.store.query(|c| {
            c.ask_all(&AskListParams {
                state: Some(AskState::Open),
                route_to: Some("user".into()),
                ..AskListParams::default()
            })
        })
    }

    /// What `p` ordered is done: no card asks for it any more.
    pub(super) fn close_cards_of(
        &self,
        p: &PrOrder,
        merged: bool,
        text: &str,
    ) -> Result<(), CaptainError> {
        match p.action {
            Action::Comment => {
                self.close_cards_for(&p.url, text)?;
                close_answered(&self.store, &p.url)
            }
            Action::Close => self.close_offers_for(&p.url),
            Action::Merge if merged => self.close_offers_for(&p.url),
            _ => Ok(()),
        }
    }

    /// `text` stands on the PR now: a card that still asks for it would post it twice.
    fn close_cards_for(&self, url: &str, text: &str) -> Result<(), CaptainError> {
        let shows = |a: &Ask| about(&a.body, url, text).is_some();
        self.close_cards(shows, "the person said so in the chat, and it is posted")
    }

    /// The PR at `url` is merged or closed on their word in the chat: a card that asks whether to do it
    /// stood there for 16 minutes more (real Claude, 12/31). One that asks about two PRs stays.
    fn close_offers_for(&self, url: &str) -> Result<(), CaptainError> {
        let offers = |a: &Ask| {
            a.kind == AskKind::Question
                && urls(&a.body).iter().eq([url])
                && offers_to_do(&a.body, &a.options, url)
        };
        self.close_cards(offers, "the person said so in the chat, and it is done")
    }

    fn close_cards(&self, over: impl Fn(&Ask) -> bool, why: &str) -> Result<(), CaptainError> {
        for a in self.open_cards()? {
            if a.author != "captain" || !over(&a) {
                continue;
            }
            let p = DismissParams {
                id: a.id.clone(),
                reason: Some(why.to_owned()),
            };
            self.store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        }
        Ok(())
    }
}
