//! What the person typed in the chat lately, for a daemon rule that rests on their own words.

use captain_core::Core;
use captain_protocol::CaptainError;

use super::pr::FRESH_MS;
use super::pr_green::since;
use super::pr_order::{row_of, spoken};
use super::push_told::NEWEST;
use crate::clock::ms_from_iso;

/// Their newest messages after `at`, the oldest first. The row of an answered card is none: it has
/// the question in it.
pub(in crate::domains) fn typed_since(
    c: &Core,
    at: &str,
    now_ms: i64,
) -> Result<Vec<String>, CaptainError> {
    let (items, cards) = since(c)?;
    let fresh = |t: &str| ms_from_iso(t).is_some_and(|t| now_ms - t <= FRESH_MS);
    let own = items.iter().filter(|m| {
        spoken(m, &items)
            && m.created_at.as_str() > at
            && fresh(&m.created_at)
            && !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id)))
    });
    // Without what they quote.
    let theirs = |body: &str| {
        let lines = body.lines().filter(|l| !l.trim_start().starts_with('>'));
        lines.collect::<Vec<_>>().join("\n")
    };
    let all: Vec<String> = own.map(|m| theirs(&m.body)).collect();
    Ok(all[all.len().saturating_sub(NEWEST)..].to_vec())
}
