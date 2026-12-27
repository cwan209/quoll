use super::*;

const HEAD: &str = "Could not push quoll/t to origin: remote: error: GH013: Repository rule violations found for refs/heads/quoll/t.        \nremote: Review all repository rules at https://github.com/acme/app/rules?ref=refs%2Fheads%2Fquoll/t        \nremote: \n";
const TAIL: &str = "To github.com:acme/app.git\n ! [remote rejected] quoll/t -> quoll/t (push declined due to repository rule violations)\nerror: failed to push some refs to 'github.com:acme/app.git'";

fn secret() -> String {
    format!(
        "{HEAD}remote: - GITHUB PUSH PROTECTION        \nremote:   ————————————————        \nremote:     Resolve the following violations before pushing again        \nremote: \nremote:     - Push cannot contain secrets        \nremote: \nremote:      (?) Learn how to resolve a blocked push        \nremote:      https://docs.github.com/code-security/x#y        \nremote: \nremote:       —— Example API Token ————————        \nremote:        locations:        \nremote:          - commit: 1111111111111111111111111111111111111111        \nremote:            path: config.js:3        \nremote:          - commit: 2222222222222222222222222222222222222222        \nremote:            path: config.js:3        \nremote: \nremote:        (?) To push, remove secret from commit(s) or follow this URL to allow the secret.        \nremote:        https://github.com/acme/app/security/secret-scanning/unblock-secret/2ab        \n{TAIL}"
    )
}

fn rule(text: &str) -> String {
    format!("{HEAD}remote: - {text}        \n{TAIL}")
}

#[test]
fn a_secret_is_the_agents_to_take_out() {
    let r = read(&secret()).unwrap();
    assert_eq!(r.secrets, ["Example API Token in config.js:3"]);
    assert!(r.rules.is_empty() && r.is_for_agent());
    let card = r.card("quoll/t");
    assert!(
        card.contains("allow it at https://github.com/acme/app/security/secret-scanning/unblock-secret/2ab, then"),
        "{card}"
    );
}

#[test]
fn a_rule_about_messages_too_and_no_other() {
    let r = read(&rule(
        "Commit message must match a given regex: ^[A-Z]+-[0-9]+",
    ))
    .unwrap();
    assert!(r.is_for_agent());
    assert!(r.fix().starts_with("Write the messages"));

    let r = read(&rule(
        "Branch name must match a given regex: ^(feature|fix)/",
    ))
    .unwrap();
    assert!(!r.is_for_agent());
    assert_eq!(
        r.card("quoll/t"),
        "Could not push quoll/t to origin: GitHub refuses it by a rule: Branch name must match a given regex: ^(feature|fix)/. Change that at https://github.com/acme/app/rules?ref=refs%2Fheads%2Fquoll/t, then try again."
    );
    let r = read(&rule(
        "Commits must have verified signatures.\nremote:   Found 1 violation:",
    ));
    assert_eq!(r.unwrap().rules, ["Commits must have verified signatures"]);
}

#[test]
fn what_is_no_refusal_of_github_keeps_its_words() {
    assert_eq!(read("Could not push x to origin: fatal: no access"), None);
    assert_eq!(read(&format!("{HEAD}{TAIL}")), None);
    let email = read("remote: error: GH007: Your push would publish a private email address.");
    let email = email.unwrap();
    assert!(!email.is_for_agent());
    assert!(
        email
            .card("b")
            .contains("https://github.com/settings/emails")
    );
}
