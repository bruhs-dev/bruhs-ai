use super::*;

fn agent() -> AcpInstance {
    let mut agent = AcpInstance::kiro("demo".into(), "Demo Agent".into(), "demo-agent");
    agent.driver = None;
    agent
}

fn plain(text: &str) {
    for mark in ['\u{2014}', '\u{2013}', '\u{2022}', '\u{00b7}'] {
        assert!(!text.contains(mark), "{text:?} uses {mark:?}");
    }
    assert!(text.ends_with('.'), "{text:?}");
}

#[test]
fn a_turned_off_provider_says_where_to_turn_it_on() {
    let mut off = agent();
    off.enabled = false;
    let text = ensure_bruhs_starts_it_and_it_is_on(&off)
        .expect_err("off")
        .to_string();
    assert_eq!(
        text,
        "Demo Agent is turned off. Turn it on in the Providers settings, then sign in."
    );
    plain(&text);
    assert!(ensure_bruhs_starts_it_and_it_is_on(&agent()).is_ok());
}

#[test]
fn a_built_in_driver_points_to_its_own_sign_in() {
    let kiro = AcpInstance::kiro("kiro".into(), "Kiro".into(), "");
    let text = ensure_bruhs_starts_it_and_it_is_on(&kiro)
        .expect_err("driver")
        .to_string();
    assert_eq!(
            text,
            "Kiro signs in through its own command line tool. Sign in there, then reopen Manage sign-in."
        );
    plain(&text);
}

#[test]
fn sign_in_failures_say_what_happened_and_what_to_do() {
    let unfinished = login_unfinished("Demo Agent").to_string();
    assert_eq!(
            unfinished,
            "The Demo Agent sign-in command exited before sign-in finished. Choose the method again and complete the steps in the terminal."
        );
    plain(&unfinished);
    let gone = method_gone("Demo Agent").to_string();
    assert_eq!(
            gone,
            "Demo Agent stopped offering this sign-in method. Reopen Manage sign-in to see the methods it offers now."
        );
    plain(&gone);
}

#[test]
fn a_session_opened_by_discovery_may_be_anonymous_and_keeps_what_is_saved() {
    assert_eq!(saved_state(false, true, false), None);
}

#[test]
fn a_session_refused_on_discovery_clears_an_old_confirmation() {
    assert_eq!(saved_state(false, false, false), Some(false));
}

#[test]
fn a_discovery_that_failed_for_another_reason_keeps_what_is_saved() {
    assert_eq!(saved_state(false, false, true), None);
}

#[test]
fn only_an_explicit_sign_in_saves_a_confirmation() {
    assert_eq!(saved_state(true, true, false), Some(true));
    assert_eq!(saved_state(true, false, false), Some(false));
}
