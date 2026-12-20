use super::Presentation;

#[test]
fn a_dialog_only_reverses_its_own_transition() {
    let mut mode = Presentation::default();
    assert!(!mode.toggle(true, true));
    assert!(!mode.toggle(false, true));
    assert!(mode.toggle(true, false));
    assert!(!mode.toggle(true, true));
    mode.settled(true);
    assert!(mode.toggle(false, true));
    assert!(!mode.toggle(false, true));
}

#[test]
fn dismissal_during_the_animation_waits_for_the_window_to_enter() {
    let mut mode = Presentation::default();
    assert!(mode.toggle(true, false));
    assert!(!mode.toggle(false, false));
    mode.settled(true);
    assert!(mode.toggle(false, true));
}

#[test]
fn leaving_manually_does_not_reenter_or_claim_a_later_manual_transition() {
    let mut mode = Presentation::default();
    assert!(mode.toggle(true, false));
    mode.settled(true);
    mode.settled(false);
    assert!(!mode.toggle(true, false));
    mode.settled(true);
    assert!(!mode.toggle(false, true));
}
