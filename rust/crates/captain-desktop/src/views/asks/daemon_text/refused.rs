//! A push that GitHub refused for what is in it, or by a rule of the repository.

use super::between;
use crate::tf;

const SECRET: &str = "GitHub found in its commits what looks like a secret: ";
const ALLOW: &str = " allow it at ";
pub const RULE: &str = "GitHub refuses it by a rule: ";
const CHANGE: &str = ". Change that at ";
const THEN: &str = ", then try again.";

pub(super) fn refused(rest: &str) -> Option<String> {
    if let Some(what) = between(rest, SECRET, ". Nothing was published") {
        let at = between(rest, ALLOW, THEN)?;
        return Some(tf!(
            "任务做完了，但 GitHub 在提交里发现了像密钥的内容，所以没有收：{what}。什么都没有公开。\n不是真的密钥：在 {at} 放行，再点「再试一次」。\n是真的：重新打开任务，写清楚该从哪里读取它。",
            "The work is done, but GitHub did not take it: its commits hold what looks like a secret: {what}. Nothing was published.\nIf it is not a real one: allow it at {at}, then click “Try again”.\nIf it is: reopen the task and say where the work should read it from."
        ));
    }
    let rule = between(rest, RULE, CHANGE)?;
    let at = between(rest, CHANGE, THEN)?;
    Some(tf!(
        "任务做完了，但 GitHub 上的一条规则不让推送：{rule}。\n在 {at} 改好，再点「再试一次」。",
        "The work is done, but a rule on GitHub does not let it be pushed: {rule}.\nChange that at {at}, then click “Try again”."
    ))
}

#[cfg(test)]
mod tests {
    use super::super::testkit::daemon_writes;
    use super::*;

    #[test]
    fn a_refusal_names_the_reason_and_the_page() {
        let card = refused("Could not push quoll/t to origin: GitHub found in its commits what looks like a secret: Example API Token in config.js:3. Nothing was published. If it is not a real one, allow it at https://github.com/acme/app/x, then try again. If it is, reopen the task and say where the work shall take it from.").unwrap();
        assert!(card.contains("Example API Token in config.js:3"), "{card}");
        assert!(card.contains("https://github.com/acme/app/x"), "{card}");
        let card = refused("Could not push quoll/t to origin: GitHub refuses it by a rule: Branch name must match a given regex: ^fix/. Change that at https://github.com/acme/app/rules, then try again.").unwrap();
        assert!(card.contains("regex: ^fix/"), "{card}");
        assert_eq!(refused("Could not push t to origin: denied"), None);
    }

    #[test]
    fn the_daemon_still_writes_every_marker() {
        daemon_writes(&[(
            "git/ship/refused.rs",
            &[
                "GitHub found in its commits ",
                "what looks like a secret: ",
                ALLOW,
                RULE,
                CHANGE,
                THEN,
            ],
        )]);
    }
}
