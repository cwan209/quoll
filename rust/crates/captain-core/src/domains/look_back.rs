//! Finding a place in the old chat (Luke 12/31): the messages that hold some words, the days with
//! talk, and the chat from a message on. `captain_history` only goes back from the newest.

use serde::{Deserialize, Serialize};

use super::captain::{MESSAGE_SELECT, message_from_row};
use crate::domains::runs::is_full_id;
use crate::error::{OrInternal, validation};
use crate::model::CaptainMessage;
use crate::sql::query;
use crate::{Core, Result};

/// Messages one search looks at, newest first: more than anybody steps through.
const MOST_FOUND: i64 = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptainFindParams {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptainSinceParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// Messages, oldest first, and whether there are more than these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptainFound {
    pub items: Vec<CaptainMessage>,
    pub more: bool,
}

/// A day of the chat, in this machine's time zone, and the first message of its talk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptainDay {
    pub day: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptainDays {
    pub items: Vec<CaptainDay>,
}

/// `text` as a LIKE pattern for "holds these words".
fn holds(text: &str) -> String {
    let mut p = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

impl Core {
    /// The turns in which the person or Quoll wrote `text` (ASCII letters in either case), without
    /// their tool calls. Whole turns, with what the person wrote during them: whether a reply
    /// shows in the chat depends on what it answers, and only the reader knows its rules.
    pub fn captain_find(&self, p: &CaptainFindParams) -> Result<CaptainFound> {
        let text = p.text.trim();
        if text.is_empty() {
            return Err(validation("text is empty"));
        }
        let mut turns: Vec<String> = query(
            &self.conn,
            "SELECT turn_id FROM captain_messages
              WHERE (kind = 'assistant_text' OR (kind = 'user_text' AND origin = 'user'))
                AND body LIKE ?1 ESCAPE '\\'
              ORDER BY id DESC LIMIT ?2",
            &[&holds(text), &(MOST_FOUND + 1)],
            |r| r.get(0).or_internal(),
        )?;
        let most = usize::try_from(MOST_FOUND).unwrap_or(0);
        let more = turns.len() > most;
        turns.truncate(most);
        turns.sort_unstable();
        turns.dedup();
        let turns = serde_json::to_string(&turns).or_internal()?;
        let items = query(
            &self.conn,
            &format!(
                "WITH hit AS MATERIALIZED (SELECT value AS turn FROM json_each(?1)),
                 span AS MATERIALIZED (
                   SELECT min(m.id) AS a, max(m.id) AS b FROM hit
                     JOIN captain_messages m ON m.turn_id = hit.turn GROUP BY hit.turn)
                 {MESSAGE_SELECT} WHERE id IN (
                   SELECT m.id FROM hit JOIN captain_messages m ON m.turn_id = hit.turn
                    WHERE m.kind <> 'tool_call'
                   UNION
                   SELECT m.id FROM span JOIN captain_messages m ON m.id BETWEEN span.a AND span.b
                    WHERE m.origin = 'user' AND m.kind = 'user_text')
                 ORDER BY id"
            ),
            &[&turns],
            message_from_row,
        )?;
        Ok(CaptainFound { items, more })
    }

    /// The days the person and Quoll talked, oldest first. One on which Quoll only read agents'
    /// news and told the person nothing is left out.
    pub fn captain_days(&self) -> Result<CaptainDays> {
        let items = query(
            &self.conn,
            "SELECT date(created_at, 'localtime') AS day, min(id) FROM captain_messages
              WHERE kind IN ('user_text', 'assistant_text') AND origin IN ('user', 'captain_say')
              GROUP BY day ORDER BY day",
            &[],
            |r| {
                Ok(CaptainDay {
                    day: r.get(0).or_internal()?,
                    id: r.get(1).or_internal()?,
                })
            },
        )?;
        Ok(CaptainDays { items })
    }

    /// The chat from message `id` on, that one first.
    pub fn captain_since(&self, p: &CaptainSinceParams) -> Result<CaptainFound> {
        if !is_full_id(&p.id, "m") {
            return Err(validation("bad message id"));
        }
        let limit = p.limit.unwrap_or(200);
        let mut items = query(
            &self.conn,
            &format!("{MESSAGE_SELECT} WHERE id >= ?1 ORDER BY id LIMIT ?2"),
            &[&p.id, &limit.saturating_add(1)],
            message_from_row,
        )?;
        let most = usize::try_from(limit).unwrap_or(0);
        let more = items.len() > most;
        items.truncate(most);
        Ok(CaptainFound { items, more })
    }
}
