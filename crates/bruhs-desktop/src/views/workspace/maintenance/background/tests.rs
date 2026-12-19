use super::{Policy, Power, Profile};
#[test]
fn scheduled_work_obeys_power_conditions_and_manual_interval_overrides() {
    let (git, health, performance) = Profile::Performance.preset();
    assert_eq!((git, health), (15, 60));
    let battery = Power {
        battery: true,
        ..Default::default()
    };
    let low = Power {
        low: true,
        ..Default::default()
    };
    let locked = Power {
        locked: true,
        ..Default::default()
    };
    assert!(!performance.pauses(Some(battery)) && !performance.pauses(Some(low)));
    assert!(performance.pauses(Some(locked)));
    let (git, health, balanced) = Profile::Balanced.preset();
    assert_eq!((git, health), (30, 300));
    assert!(balanced.pauses(Some(low)));
    assert!(!balanced.pauses(Some(battery)));
    let (git, health, saver) = Profile::BatterySaver.preset();
    assert_eq!((git, health), (0, 900));
    assert!(saver.pauses(Some(battery)));
    assert!(saver.pauses(None));
    assert!(!saver.pauses(Some(Power::default())));
    assert!(!Policy::default().pauses(None));
}
