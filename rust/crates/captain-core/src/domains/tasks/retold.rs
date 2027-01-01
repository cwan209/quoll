//! A task's result written anew by Quoll: its agent's words were right when it wrote them, and then
//! the person asked for more, or did what was left to them (real Claude, 1/1). Kept as history like
//! a note; the newest counts.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::OrInternal as _;
use crate::sql::{object, query};
use crate::{CommandOutput, Core, Ctx, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetellParams {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retold {
    pub text: String,
    pub at: String,
}

impl Core {
    pub fn task_retell(&mut self, ctx: &Ctx, p: &RetellParams) -> Result<CommandOutput<()>> {
        self.command("task.retell", ctx, p, |tx| {
            let text = format!("Result written anew:\n{}", p.text);
            let note = json!({ "kind": "note", "text": text, "retold": p.text });
            tx.emit("task.logged", "task", &p.id, object(note))?;
            Ok(())
        })
    }

    pub fn task_retold(&self, id: &str) -> Result<Option<Retold>> {
        let newest = query(
            &self.conn,
            "SELECT payload ->> '$.retold', ts FROM events
             WHERE type = 'task.logged' AND entity_id = ?1 AND payload ->> '$.retold' IS NOT NULL
             ORDER BY seq DESC LIMIT 1",
            &[&id as &dyn rusqlite::ToSql],
            |r| {
                Ok(Retold {
                    text: r.get(0).or_internal()?,
                    at: r.get(1).or_internal()?,
                })
            },
        )?;
        Ok(newest.into_iter().next())
    }
}
