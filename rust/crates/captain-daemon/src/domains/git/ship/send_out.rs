//! `captain.readyPr` (1.111): the person told Quoll to send a PR out for review. It pushes what the
//! task of the PR's branch has beyond it, and takes the PR out of draft. Quoll had them run `git push`
//! and `gh pr ready` for that by hand: a PR that goes out from a subtask's branch had no way in, and
//! only the person could mark one ready (Luke, 12/31). Whether they said so is
//! `captain/service/send_told.rs`.

use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};

use super::ShipTrees;
use super::open_pr::refuse;
use super::pr_buttons::failed;
use crate::domains::captain::service::push_second_look::{Going, SEND_OUT};
use crate::domains::captain::service::push_told::UNCLEAR;
use crate::domains::captain::service::send_told::not_told_to_send;
use crate::domains::sources::pace::PrMoved;
use crate::domains::subscriptions::pr_links::prs_in;

#[derive(Debug, Deserialize)]
pub struct Params {
    pub url: String,
    /// The person's words that ask for it, copied.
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

fn ask_first(number: &str) -> String {
    format!(
        "ask them on a card: `capi ask create \"Send #{number} out for review?\" --route-to user --options \"Send it out for review\" --options \"Leave it\"` (in their language, with the PR's title and full URL below the question), then run this again with their answer as --words. Never give them a command to run instead"
    )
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
        if let Some(why) = self.why_not_sent(&url, &seen.title, &p.words).await? {
            return Err(
                CaptainError::new(ErrorCode::Forbidden, format!("Not sent out: {why}"))
                    .with_hint(ask_first(number)),
            );
        }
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
                format!("Sent out for review, as the person asked: {url}"),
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

    async fn why_not_sent(
        &self,
        url: &str,
        title: &str,
        words: &str,
    ) -> Result<Option<&'static str>, CaptainError> {
        let look = |read: Option<&str>| {
            let now = self.rt.clock.now_ms();
            (self.store).query(|c| not_told_to_send(c, url, words, now, read))
        };
        let no = look(None)?;
        if no != Some(UNCLEAR) {
            return Ok(no);
        }
        let going = Going {
            rules: &SEND_OUT,
            what: format!("send the PR {url} \"{title}\" out for review"),
            others: Vec::new(),
        };
        let read = self.push_read.order(&self.rt, &self.store, &going).await;
        // Anew: they may have written meanwhile.
        read.map_or(Ok(no), |quote| look(Some(&quote)))
    }
}
