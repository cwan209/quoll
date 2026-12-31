use std::path::Path;

use super::launch::resume_brief;
use super::upkeep::hours;
use super::*;

#[test]
fn captain_policy_refuses_writes() {
    let p = captain_policy();
    let deny = p.deny_rules.unwrap_or_default();
    assert!(deny.iter().any(|r| r == "Bash(gh pr create*)"));
    assert!(deny.iter().any(|r| r.starts_with("Bash(git commit")));
    // A merge is refused, a look at how one would go is not.
    assert!(deny.contains(&"Bash(git merge *)".to_owned()));
    assert!(!deny.contains(&"Bash(git merge*)".to_owned()));
    let p = with_drafts(captain_policy(), Path::new("/h/captain/drafts"));
    assert!(
        p.allow_rules
            .unwrap_or_default()
            .contains(&"Write(//h/captain/drafts/**)".to_owned())
    );
    assert_eq!(p.writes_only_in.as_deref(), Some("/h/captain/drafts"));
}

/// Luke 12/29: small things need no task, so nothing may be left that only forces one.
#[test]
fn a_free_captain_has_the_tools_for_small_things() {
    let p = with_free_bash(with_drafts(
        captain_policy(),
        Path::new("/h/captain/drafts"),
    ));
    let tools = p.allowed_tools.unwrap_or_default();
    for t in ["Bash", "Edit", "Write", "WebFetch", "WebSearch"] {
        assert!(tools.iter().any(|x| x == t), "{t}");
    }
    let deny = p.deny_rules.unwrap_or_default();
    assert!(!deny.iter().any(|r| r.starts_with("Bash(git push")));
    for kept in ["Bash(gh pr merge*)", "Bash(pkill *)"] {
        assert!(deny.iter().any(|r| r == kept), "{kept}");
    }
    assert!(!deny.iter().any(|r| r.starts_with("Bash(git commit")));
    assert_eq!(p.confine, Some(captain_adapters::Confine::Nothing));
    assert_eq!(p.read_only_cwd, None);
}

#[test]
fn labels_and_hours() {
    assert_eq!(
        actor_label("run:r_0123456789abcdef0123456789abcdef"),
        "run r_89abcdef"
    );
    assert_eq!(creator_label("user"), "the person, by hand");
    assert_eq!(hours(72 * 3_600_000), "72 h");
    assert_eq!(hours(1500), "2 s");
    assert_eq!(resume_brief(&[]), "");
}
