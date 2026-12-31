//! `captain.readyPr` (1.111): the person told Quoll to send a PR out for review. It pushes what the
//! task of the PR's branch has beyond it, and takes the PR out of draft. Quoll had them run `git push`
//! and `gh pr ready` for that by hand: a PR that goes out from a subtask's branch had no way in, and
//! only the person could mark one ready (Luke, 12/31).

use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};

use super::ShipTrees;
use super::open_pr::refuse;
use super::pr_buttons::failed;
use crate::domains::sources::pace::PrMoved;
use crate::domains::subscriptions::pr_links::prs_in;

#[derive(Debug, Deserialize)]
pub struct Params {
    pub url: String,
    /// The person's words that ask for it, copied: kept with the task, and read by nobody here (Luke, 12/31:
    /// what is allowed is for the repository to say).
    pub words: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub url: String,
    pub title: String,
    pub pushed: bool,
    pub marked_ready: bool,
}

impl ShipTrees {
    pub(super) async fn send_out(&self, p: &Params) -> Result<Sent, CaptainError> {
        let Some((key, url)) = prs_in(&p.url).into_iter().next() else {
            return Err(refuse(
                "give the PR's full URL, https://github.com/<owner>/<repo>/pull/<number>",
                "`capi task prs <task>` lists those of a task",
            ));
        };
        let number = url.rsplit('/').next().unwrap_or_default();
        let seen = self.seen(None, &url).await?;
        if seen.state != "OPEN" {
            let state = seen.state.to_lowercase();
            let why = format!("#{number} is {state} already");
            return Err(CaptainError::new(ErrorCode::Conflict, why));
        }
        let owner = self.owner(&seen)?;
        let mut pushed = false;
        if let Some(task) = &owner {
            pushed = self.bring_up(task, (&key, &url), &seen, true).await?.1;
        }
        let of = owner.as_ref().map(|t| t.id.as_str());
        if seen.is_draft {
            let out = self.gh_of(of, &["pr", "ready", &url]).await?;
            if out.code != 0 {
                let mut e = failed(&out);
                if pushed {
                    e.body.message = format!("The commits are pushed. {}", e.body.message);
                }
                return Err(e);
            }
            self.rt.bus.emit(&PrMoved);
        }
        if let Some(id) = of.filter(|_| pushed || seen.is_draft) {
            self.note(
                id,
                format!(
                    "Sent out for review: {url}. The person's words: {}",
                    p.words.trim()
                ),
            )?;
        }
        tracing::info!(url, pushed, draft = seen.is_draft, "PR sent out for review");
        Ok(Sent {
            url,
            title: seen.title,
            pushed,
            marked_ready: seen.is_draft,
        })
    }
}
