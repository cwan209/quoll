//! What the person wrote in the chat of late.

use captain_core::Core;
use captain_protocol::CaptainError;

use super::pr_changed::of_this_one;
use super::pr_green::since;
use super::pr_order::spoken;
use crate::clock::ms_from_iso;

/// "Fix the fetchers in 9811, then push it there" is an order until that work is done.
pub(super) const LASTS_MS: i64 = 24 * 60 * 60 * 1000;

/// What the person wrote in the chat lately, oldest first, but for what is about another PR of `url`'s number.
pub(in crate::domains) fn written_lately(
    c: &Core,
    url: &str,
    now_ms: i64,
) -> Result<Vec<String>, CaptainError> {
    let items = of_this_one(c, since(c)?.0, url)?;
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= LASTS_MS);
    let mine = items
        .iter()
        .filter(|m| fresh(&m.created_at) && spoken(m, &items));
    Ok(mine.map(|m| m.body.clone()).collect())
}
