//! What the person signs in to before any task can go out: gh, or git at the remote. An SSH key has
//! to be loaded again after many a restart of the computer, and each finished task then had a card
//! and a click of its own (exploratory test, 12/29).

use super::refused::{BY_A_RULE, CHANGE_AT};

/// Who does not let Quoll in, in the words of gh or git: the same for every task it keeps back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LockedOut {
    /// gh names the command in each of its refusals: no account, an expired one, a wrong token.
    Gh,
    /// The remote as git names it, which tells two servers apart.
    Git(String),
    /// Signed in, and not allowed to push or to open a PR: true of one repository only.
    NoRight,
    /// The account in use does not see the repository: with a private one of their other account,
    /// GitHub says that there is none (exploratory test, 12/29).
    NotSeen,
    /// The rule of the repository that `refused.rs` names: it stops every branch alike.
    Rule(String),
}

/// A program asked the person and got a no, or nobody was there. Trying again by itself would ask
/// them every few minutes.
const ASKED: [&str; 3] = ["agent refused operation", "signing failed", "cancel"];

impl LockedOut {
    /// Not a password that was refused: a server can lock an account that keeps sending it.
    pub(super) fn of(why: &str) -> Option<Self> {
        if let Some(rule) = every_branch(why) {
            return Some(Self::Rule(rule.to_owned()));
        }
        if why.contains("gh auth login") {
            return Some(Self::Gh);
        }
        let low = why.to_lowercase();
        if ASKED.iter().any(|w| low.contains(w)) {
            return None;
        }
        if low.lines().any(no_right) {
            return Some(Self::NoRight);
        }
        if NOT_SEEN.iter().any(|w| low.contains(w)) {
            return Some(Self::NotSeen);
        }
        low.lines().find_map(git).map(Self::Git)
    }

    /// Whether it is true of one repository, and says nothing about the others.
    pub(super) const fn is_of_one_repo(&self) -> bool {
        matches!(self, Self::NoRight | Self::NotSeen | Self::Rule(_))
    }

    /// Starts the note on a task that waits for the sign-in another task's card asks for.
    pub(super) const fn note(&self) -> &'static str {
        match self {
            Self::Gh => GH_NOTE,
            Self::Git(_) => GIT_NOTE,
            Self::NoRight => NO_RIGHT_NOTE,
            Self::NotSeen => NOT_SEEN_NOTE,
            Self::Rule(_) => RULE_NOTE,
        }
    }
}

/// GitHub's words for a token or an account that may not push ("ERROR: Permission to acme/app.git
/// denied to me.") or open a PR, in lower case.
const NO_RIGHT: [&str; 4] = [
    ".git denied to ",
    "resource not accessible by ",
    "does not have the correct permissions to execute",
    "must be a collaborator",
];

/// gh and git, in lower case, about a repository that is gone or that this account may not see.
const NOT_SEEN: [&str; 2] = ["could not resolve to a repository", "repository not found"];

const GH_NOTE: &str = "gh is not signed in to GitHub: ";
const GIT_NOTE: &str = "The remote does not let git in: ";
const NO_RIGHT_NOTE: &str = "This GitHub account may not deliver here: ";
const NOT_SEEN_NOTE: &str = "The account in use does not see this repository: ";
const RULE_NOTE: &str = "A rule on GitHub does not let it be pushed: ";
pub(super) const NOTES: [&str; 5] = [GH_NOTE, GIT_NOTE, NO_RIGHT_NOTE, NOT_SEEN_NOTE, RULE_NOTE];

/// Rules that are not about what a task's files or messages hold.
const EVERY_BRANCH: [&str; 5] = [
    "Your push would publish a private email",
    "Commits must have verified signatures",
    "Branch name must ",
    "Cannot create ref due to creations being restricted",
    "Changes must be made through a pull request",
];

/// The rules on the card of `refused.rs`, when each stops every branch.
fn every_branch(why: &str) -> Option<&str> {
    let (_, rest) = why.split_once(BY_A_RULE)?;
    let (rules, _) = rest.split_once(CHANGE_AT)?;
    rules
        .split("; ")
        .all(|r| EVERY_BRANCH.iter().any(|w| r.starts_with(w)))
        .then_some(rules)
}

fn no_right(line: &str) -> bool {
    NO_RIGHT.iter().any(|w| line.contains(w))
}

fn git(line: &str) -> Option<String> {
    // "git@github.com: Permission denied (publickey)."
    if let Some((who, _)) = line.split_once(": permission denied (publickey") {
        return Some(who.rsplit(' ').next()?.to_owned());
    }
    // "fatal: could not read Username for 'https://github.com': terminal prompts disabled"
    if let Some((_, rest)) = line.split_once("could not read username for '") {
        return Some(rest.split('\'').next()?.to_owned());
    }
    // "ERROR: The 'acme' organization has enabled or enforced SAML SSO.", and from gh "Resource
    // protected by organization SAML enforcement. You must grant your … token access": a company's
    // sign-in runs out after a day or so.
    if line.contains("saml") {
        let named = line
            .split_once("the '")
            .and_then(|(_, w)| w.split_once('\''));
        return Some(named.map_or("saml", |(org, _)| org).to_owned());
    }
    // It names no server.
    let unknown = "host key verification failed";
    line.contains(unknown).then(|| unknown.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_does_not_let_quoll_in() {
        let git = |who: &str| Some(LockedOut::Git(who.into()));
        for (why, who) in [
            (
                "Could not push quoll/t_1 to origin: git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
                git("git@github.com"),
            ),
            (
                "Could not push x to origin: git push failed (128): Warning: added\ngit@git.acme.test: Permission denied (publickey,password).",
                git("git@git.acme.test"),
            ),
            (
                "Could not push x to origin: fatal: could not read Username for 'https://github.com': terminal prompts disabled",
                git("https://github.com"),
            ),
            (
                "Host key verification failed.\nfatal: Could not read from remote repository.",
                git("host key verification failed"),
            ),
            ("please run:  gh auth login", Some(LockedOut::Gh)),
            (
                "Could not push x to origin: ERROR: The 'acme' organization has enabled or enforced SAML SSO.\nTo access this repository, you must use the HTTPS remote",
                git("acme"),
            ),
            (
                "Pushed x, but gh could not open a PR: GraphQL: Resource protected by organization SAML enforcement. You must grant your OAuth token access to this organization.",
                git("saml"),
            ),
            (
                "sign_and_send_pubkey: signing failed for ED25519 \"k\" from agent: agent refused operation\ngit@github.com: Permission denied (publickey).",
                None,
            ),
            (
                "fatal: Authentication failed for 'https://github.com/a/b.git/'",
                None,
            ),
            (
                "Could not push x to origin: remote: Permission to a/b.git denied to me.\nfatal: unable to access 'https://github.com/a/b.git/': The requested URL returned error: 403",
                Some(LockedOut::NoRight),
            ),
            (
                "Pushed x, but gh could not open a PR: pull request create failed: GraphQL: Resource not accessible by personal access token (createPullRequest)",
                Some(LockedOut::NoRight),
            ),
            (
                "Pushed x, but gh could not open a PR: GraphQL: Could not resolve to a Repository with the name 'acme/app'. (repository)",
                Some(LockedOut::NotSeen),
            ),
            (
                "Could not push x to origin: ERROR: Repository not found.\nfatal: Could not read from remote repository.",
                Some(LockedOut::NotSeen),
            ),
            ("open x: Permission denied", None),
        ] {
            assert_eq!(LockedOut::of(why), who, "{why}");
        }
    }
}
