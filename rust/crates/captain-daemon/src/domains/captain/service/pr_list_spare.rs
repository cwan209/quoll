//! Lists of PRs that the person does not need: 14 came in 23 minutes, seven with nothing new (real
//! Claude, 12/28).

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::{CaptainMessage, CaptainMessageKind, Core, Origin};
use captain_protocol::{CaptainError, ErrorCode};

use super::Captain;
use super::pr::DONE;
use super::pr_list::{LOOK_BACK, PASSED, how};
use crate::clock::ms_from_iso;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::NO_CHECKS;
use crate::domains::subscriptions::pr_links::prs_in;
use crate::domains::subscriptions::service::fence;

/// Whether Quoll itself merged or closed the PR `key` here. The chat has a line for each then: the
/// list above it misleads nobody.
fn ended_here(items: &[CaptainMessage], key: &str) -> bool {
    let rows = items.iter().filter(|m| m.kind == CaptainMessageKind::Event);
    rows.filter_map(|m| m.body.strip_prefix(DONE))
        .filter(|row| row.starts_with("merge ") || row.starts_with("close "))
        .any(|row| prs_in(row).iter().any(|(k, _)| k == key))
}

/// Whether the person can merge one of `left`, as far as anybody knows.
fn one_can_go(c: &Core, items: &[CaptainMessage], left: &[String]) -> Result<bool, CaptainError> {
    // A source forgets those that ended before.
    for key in left.iter().filter(|key| !ended_here(items, key)) {
        let can = |pr| [PASSED, NO_CHECKS].contains(&how(&pr));
        if last_seen(c, key)?.is_none_or(can) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a list would tell the person after `gone` left it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Worth {
    /// The one in the chat calls an ended PR open, and nothing there says otherwise.
    Due,
    /// They saw each PR end; another of the list may be ready.
    Perhaps,
    /// They saw that too, and have nothing to merge: "只剩一个 PR，先不合".
    Nothing,
}

/// `others`: those of the list beside `gone`.
pub(super) fn worth(c: &Core, gone: &[&str], others: &[String]) -> Result<Worth, CaptainError> {
    // Somebody approved one, or its checks passed: Quoll weighs that itself.
    if gone.is_empty() {
        return Ok(Worth::Perhaps);
    }
    let items = lately(c)?;
    Ok(if !gone.iter().all(|key| ended_here(&items, key)) {
        Worth::Due
    } else if one_can_go(c, &items, others)? {
        Worth::Perhaps
    } else {
        Worth::Nothing
    })
}

fn lately(c: &Core) -> Result<Vec<CaptainMessage>, CaptainError> {
    let page = c.captain_history(&CaptainHistoryParams {
        limit: Some(LOOK_BACK),
        cursor: None,
    })?;
    Ok(page.items)
}

/// What the person wrote since the turn `turn` began, which its list knows nothing of: "这四个 PR 现在都能
/// 合并" came four seconds after they had ordered three of them. The id of the message, and what to do.
fn wrote_since(items: &[CaptainMessage], turn: &str) -> Option<(String, String)> {
    let at = |m: &CaptainMessage| ms_from_iso(&m.created_at);
    let began = items
        .iter()
        .filter(|m| m.turn_id == turn)
        .filter_map(at)
        .min()?;
    let theirs = |m: &&CaptainMessage| {
        m.origin == Origin::User && m.kind == CaptainMessageKind::UserText && m.turn_id != turn
    };
    let new = items.iter().rev().find(theirs)?;
    at(new).is_some_and(|t| t > began).then(|| {
        let text = format!(
            "Not sent: the person wrote this after you began, and it comes to you next:\n{}\nWhen it orders or puts off what the list offers, send no list now. Otherwise send it again.",
            fence("the person", &new.body, 600)
        );
        (new.id.clone(), text)
    })
}

impl Captain {
    /// An error, once for each message, when the person wrote one after the turn of a list began.
    pub(super) fn nothing_ordered_since(&self) -> Result<(), CaptainError> {
        let turn = self.lock().chat.say_turn();
        let items = self.store.query(lately)?;
        match wrote_since(&items, &turn) {
            Some((id, text)) if self.ended_prs.is_new(&id) => {
                Err(CaptainError::new(ErrorCode::Validation, text))
            }
            _ => Ok(()),
        }
    }
}
