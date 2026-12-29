use captain_core::domains::asks::DismissParams;

use super::super::landing::tests::Setup;

const SIGNED_OUT: &str = "Pushed x, but gh could not open a PR: To get started with GitHub CLI, please run:  gh auth login";
const AWAY: &str = "Could not push x to origin: Could not resolve host: github.com";

#[tokio::test]
async fn a_task_that_waits_for_the_sign_in_has_the_card_of_another() {
    let s = Setup::new();
    let a = s.work("a", "a.txt", "a\n").await;
    let b = s.work("b", "b.txt", "b\n").await;
    for t in [&a, &b] {
        s.pass(t).await;
        s.ship.not_sent(t, SIGNED_OUT).unwrap();
    }
    let card = s.open_cards()[0].id.clone();
    let named = |id: &str| {
        let all = s.ship.held_up();
        all.into_iter()
            .find(|u| u.task_id == id)
            .map(|u| (u.ask_id, u.why))
    };
    let waits = Some((card.clone(), SIGNED_OUT.to_owned()));
    assert_eq!((named(&a.id), named(&b.id)), (waits.clone(), waits.clone()));

    // Closed by the person, both are still not delivered.
    let p = DismissParams {
        id: card,
        reason: None,
    };
    s.st.command_as("user", |c, ctx| c.ask_dismiss(ctx, &p))
        .unwrap();
    assert_eq!((named(&a.id), named(&b.id)), (waits.clone(), waits));
}

#[tokio::test]
async fn a_short_outage_is_not_told() {
    let s = Setup::new();
    let a = s.work("a", "a.txt", "a\n").await;
    s.pass(&a).await;
    s.ship.not_sent(&a, AWAY).unwrap();
    assert!(s.ship.held_up().is_empty());
}
