//! Opening a lookout's page, in a browser of its own that nobody sees, and telling a page from a
//! sign-in form or an error.

use captain_core::domains::lookouts::BlindWhy;
use captain_protocol::CaptainError;
use url::Url;

use super::super::browser::session::{Link, Reading};
use super::super::browser::start_apart;
use crate::runtime::Runtime;

#[derive(Debug, Clone)]
pub struct Page {
    pub text: String,
    pub links: Vec<Link>,
}

/// Why nothing was seen, with a detail for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unseen {
    pub why: BlindWhy,
    pub detail: String,
}

impl Unseen {
    pub(super) fn not_reached(detail: impl Into<String>) -> Self {
        Self {
            why: BlindWhy::NotReached,
            detail: detail.into(),
        }
    }
}

/// Read `url` with the sign-in that `profile` holds.
pub async fn open(rt: &Runtime, profile: &str, url: &str) -> Result<Page, Unseen> {
    let failed = |e: CaptainError| Unseen::not_reached(e.body.message);
    let s = start_apart(rt, profile, false).await.map_err(failed)?;
    let read = async {
        let tab = s.new_tab(None, false).await?;
        s.read(&tab.id, url).await
    }
    .await;
    if let Err(e) = s.keep_sign_ins(rt.clock.now_ms()).await {
        tracing::warn!(error = %e, profile, "a lookout's sign-in may not last");
    }
    s.stop().await;
    judge(url, read.map_err(failed)?)
}

/// Addresses that sign-in pages have.
fn signs_in(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    let words = [
        "login", "log-in", "signin", "sign-in", "sign_in", "sso", "saml", "oauth",
    ];
    let path = url.path().to_ascii_lowercase();
    path.split('/')
        .any(|part| words.iter().any(|w| part.contains(w)))
        || host.split('.').any(|part| {
            matches!(
                part,
                "login" | "accounts" | "auth" | "sso" | "signin" | "id"
            )
        })
}

/// A page, or the reason why it is not the one that was asked for.
fn judge(asked: &str, read: Reading) -> Result<Page, Unseen> {
    let sent_away = match (Url::parse(asked), Url::parse(&read.url)) {
        (Ok(a), Ok(b)) => !signs_in(&a) && signs_in(&b),
        _ => false,
    };
    if read.password || sent_away || matches!(read.status, 401 | 403) {
        return Err(Unseen {
            why: BlindWhy::SignIn,
            detail: read.url,
        });
    }
    if read.status >= 400 {
        return Err(Unseen::not_reached(format!("HTTP {}", read.status)));
    }
    if read.text.trim().is_empty() {
        return Err(Unseen::not_reached("the page is empty"));
    }
    Ok(Page {
        text: read.text,
        links: read.links,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://status.example.com/incidents";

    fn why(url: &str, status: u16, password: bool, text: &str) -> Option<BlindWhy> {
        let read = Reading {
            text: text.into(),
            links: Vec::new(),
            status,
            password,
            url: url.into(),
        };
        judge(URL, read).err().map(|u| u.why)
    }

    #[test]
    fn a_sign_in_page_is_told_from_the_page_and_from_an_error() {
        let sign_in = Some(BlindWhy::SignIn);
        let broken = Some(BlindWhy::NotReached);
        assert_eq!(why(URL, 200, false, "All good"), None);
        assert_eq!(why(URL, 0, false, "All good"), None);
        assert_eq!(why(URL, 200, true, "Password"), sign_in);
        assert_eq!(why(URL, 403, false, "No"), sign_in);
        let sso = "https://accounts.example.org/v3/signin/identifier";
        assert_eq!(why(sso, 200, false, "Email"), sign_in);
        assert_eq!(
            why(
                "https://status.example.com/login?next=x",
                200,
                false,
                "Email"
            ),
            sign_in
        );
        // Moved to another address of its own.
        assert_eq!(
            why("https://example.com/status", 200, false, "All good"),
            None
        );
        assert_eq!(why(URL, 502, false, "Bad gateway"), broken);
        assert_eq!(why(URL, 200, false, " \n"), broken);
    }
}
