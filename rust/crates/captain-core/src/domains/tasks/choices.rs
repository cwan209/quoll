//! What a worker decided that nobody had told it, each at the line where it is decided (Luke 1/1).
//! The person reads those before the rest of the change. They are history like a note: the newest
//! list of a task counts, and its words stand among the task's notes.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::rows::subtree_ids;
use crate::error::OrInternal as _;
use crate::sql::{object, query, resolve_id};
use crate::{CommandOutput, Core, Ctx, Result};
use captain_protocol::IdKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub task_id: String,
    pub path: String,
    pub line: usize,
    /// The line itself: it finds the place again once other work moved it.
    pub text: String,
    pub what: String,
    pub instead: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetChoices {
    pub id: String,
    pub choices: Vec<Choice>,
}

/// The newest list of one task.
fn of(conn: &Connection, task: &str) -> Result<Vec<Choice>> {
    let newest: Vec<String> = query(
        conn,
        "SELECT payload ->> '$.choices' FROM events
         WHERE type = 'task.logged' AND entity_id = ?1 AND payload ->> '$.choices' IS NOT NULL
         ORDER BY seq DESC LIMIT 1",
        &[&task as &dyn rusqlite::ToSql],
        |r| r.get(0).or_internal(),
    )?;
    newest
        .first()
        .map_or(Ok(Vec::new()), |t| serde_json::from_str(t).or_internal())
}

impl Core {
    pub fn task_set_choices(&mut self, ctx: &Ctx, p: &SetChoices) -> Result<CommandOutput<()>> {
        self.command("task.choices", ctx, p, |tx| {
            let said: Vec<String> = p
                .choices
                .iter()
                .map(|c| format!("{}:{} {} ({})", c.path, c.line, c.what, c.instead))
                .collect();
            let text = if said.is_empty() {
                "Decided without being told: nothing".to_owned()
            } else {
                format!("Decided without being told:\n{}", said.join("\n"))
            };
            tx.emit(
                "task.logged",
                "task",
                &p.id,
                object(json!({ "kind": "note", "text": text, "choices": p.choices })),
            )?;
            Ok(())
        })
    }

    pub fn task_own_choices(&self, id: &str) -> Result<Vec<Choice>> {
        of(&self.conn, id)
    }

    /// Those of a task and of all below it, in the order of the tree.
    pub fn task_choices(&self, r: &str) -> Result<Vec<Choice>> {
        let id = resolve_id(&self.conn, IdKind::Task, r)?;
        let mut all = Vec::new();
        for task in subtree_ids(&self.conn, &id)? {
            all.extend(of(&self.conn, &task)?);
        }
        Ok(all)
    }
}
