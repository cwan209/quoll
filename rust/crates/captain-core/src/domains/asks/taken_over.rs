//! An agent whose conversation is gone is replaced by a new one, which is not resumed from it. What
//! the first one asked is still on a card, and the answer went to nobody (exploratory test, 12/30).

use serde::{Deserialize, Serialize};

use super::{select_asks, write};
use crate::model::{Ask, AskKind};
use crate::tx::Ctx;
use crate::{CommandOutput, Core, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeOverParams {
    /// The run whose session is gone.
    pub from: String,
    /// The new agent's run.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeOverResult {
    pub taken: usize,
}

impl Core {
    /// The open questions of `from`, and of the runs it carried on, become those of `to`.
    pub fn ask_take_over(
        &mut self,
        ctx: &Ctx,
        p: &TakeOverParams,
    ) -> Result<CommandOutput<TakeOverResult>> {
        let before = self.run_and_before(&p.from)?;
        self.command("ask.takeOver", ctx, p, |tx| {
            let mut taken = 0;
            for run in &before {
                let open = select_asks(
                    tx.conn,
                    "WHERE run_id = ?1 AND state = 'open' AND author = 'run:' || ?1 ORDER BY id",
                    &[run],
                )?;
                // A permission request dies with the process that waits for it.
                for ask in open.iter().filter(|a| a.kind == AskKind::Question) {
                    let after = Ask {
                        run_id: Some(p.to.clone()),
                        author: format!("run:{}", p.to),
                        ..ask.clone()
                    };
                    write(tx, "ask.routed", ask, &after, Some("a new agent took over"))?;
                    taken += 1;
                }
            }
            Ok(TakeOverResult { taken })
        })
    }
}
