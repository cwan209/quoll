//! Whether a page took what was typed or pressed. Chrome answers an input event the same way when it
//! drops it, as it does for a page it has not drawn yet: `do` said nothing, the field kept its old
//! value, and a check that could not finish became a card for the person (real Claude, 12/28).

use std::time::{Duration, Instant};

use captain_protocol::{CaptainError, ErrorCode};
use serde_json::{Value, json};

use super::{Session, err};

/// Notes the first event of `kinds` in the element's page, before the page itself can stop it. Only
/// for what gets such events itself: those of a frame stay in the frame.
const LISTEN: &str = r"function(kinds,typing){
  const el=this, d=el.ownerDocument, w=d&&d.defaultView;
  if(!w||el.tagName==='IFRAME'||(typing&&!el.isContentEditable&&!/^(INPUT|TEXTAREA)$/.test(el.tagName))) return null;
  const s={took:false,text:'value' in el?el.value:el.textContent};
  for(const k of kinds) w.addEventListener(k,()=>{s.took=true;},{capture:true,once:true});
  el[Symbol.for('quoll.input')]=s;
  return null;
}";

/// `lost`: no such event came, and the element is as it was.
const TOOK: &str = r"function(){
  const key=Symbol.for('quoll.input'), s=this[key];
  delete this[key];
  return s&&!s.took&&s.text===('value' in this?this.value:this.textContent)?'lost':null;
}";

const LOST: &str = "lost";
const TYPING: [&str; 4] = ["keydown", "beforeinput", "input", "compositionstart"];
const PRESSING: [&str; 2] = ["pointerdown", "mousedown"];

const DRAWN: &str =
    "new Promise(r=>{requestAnimationFrame(()=>r(true));setTimeout(()=>r(false),250);})";
const DRAWN_WITHIN: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy)]
pub(super) enum Input {
    Typing,
    Pressing,
}

impl Session {
    pub(super) async fn listen_for(
        &self,
        session: &str,
        node: i64,
        r: &str,
        what: Input,
    ) -> Result<(), CaptainError> {
        let (kinds, typing) = match what {
            Input::Typing => (&TYPING[..], true),
            Input::Pressing => (&PRESSING[..], false),
        };
        let args = json!([{ "value": kinds }, { "value": typing }]);
        self.ask_element(session, node, r, LISTEN, args).await?;
        Ok(())
    }

    /// False only when the page surely took nothing. An element that is gone has taken it.
    pub(super) async fn took(&self, session: &str, node: i64, r: &str) -> bool {
        let said = self.ask_element(session, node, r, TOOK, json!([])).await;
        !matches!(said, Ok(Some(s)) if s == LOST)
    }

    /// Has Chrome draw the page, after which it takes input.
    pub(super) async fn have_drawn(&self, session: &str) -> Result<(), CaptainError> {
        let deadline = Instant::now() + DRAWN_WITHIN;
        loop {
            self.bring_up(session)?;
            if self.eval_later(session, DRAWN).await? != Value::Bool(false)
                || Instant::now() >= deadline
            {
                return Ok(());
            }
        }
    }
}

/// Loading the page again did not bring such a tab back in 13 of 13 tries on a Mac, a new tab in the
/// same Chrome worked in 12 of 12 (12/28).
pub(super) fn lost(r: &str, what: Input) -> CaptainError {
    let what = match what {
        Input::Typing => "got none of the text, twice",
        Input::Pressing => "did not get the click, twice",
    };
    err(ErrorCode::Conflict, format!("{r} {what}")).with_hint(
        "nothing happened on the page. This tab may take no input any more, also after loading the page again: open the same address in a new tab and repeat the step there",
    )
}
