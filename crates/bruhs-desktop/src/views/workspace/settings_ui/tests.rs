use super::{
    calendar_detail, format_value, slider_fraction, slider_value_at, snap, whisper_model_for_key,
    whisper_options, EpochMs,
};
use ::core::prelude::v1::test;
use bruhs_models::{GoogleCalendarSyncState, WhisperModel};

#[test]
fn snap_rounds_to_grid_and_clamps_like_web() {
    assert_eq!(snap(7.4, Some(0.0), None, 1.0), 7.0);
    assert_eq!(snap(7.6, Some(0.0), None, 1.0), 8.0);
    assert_eq!(snap(-3.0, Some(0.0), None, 1.0), 0.0);
    assert_eq!(snap(99.0, Some(2.0), Some(20.0), 1.0), 20.0);
    assert_eq!(snap(0.73, Some(0.5), Some(0.95), 0.05), 0.75);
    assert_eq!(snap(5.0, None, None, 0.0), 5.0);
}

#[test]
fn format_follows_step_grid_like_web() {
    assert_eq!(format_value(60.0, 1.0), "60");
    assert_eq!(format_value(0.75, 0.05), "0.75");
}

#[test]
fn slider_fraction_tracks_the_thumb_centre() {
    assert_eq!(slider_fraction(2.0, 2.0, 20.0), 0.0);
    assert_eq!(slider_fraction(20.0, 2.0, 20.0), 1.0);
    assert_eq!(slider_fraction(11.0, 2.0, 20.0), 0.5);
    assert_eq!(slider_fraction(5.0, 5.0, 5.0), 0.0);
}

#[test]
fn slider_value_at_maps_pointer_to_snapped_values() {
    // 216 px track: 16 px thumb leaves 200 px of travel.
    assert_eq!(slider_value_at(0.0, 216.0, 2.0, 20.0, 1.0), 2.0);
    assert_eq!(slider_value_at(216.0, 216.0, 2.0, 20.0, 1.0), 20.0);
    assert_eq!(slider_value_at(108.0, 216.0, 2.0, 20.0, 1.0), 11.0);
    assert_eq!(slider_value_at(112.0, 216.0, 0.5, 0.95, 0.05), 0.75);
    assert_eq!(slider_value_at(-40.0, 216.0, 0.5, 0.95, 0.05), 0.5);
}

#[test]
fn calendar_detail_says_when_it_last_synced() {
    let mut state = GoogleCalendarSyncState::connected(Some("me@example.com".into()));
    assert_eq!(
        calendar_detail(&state, EpochMs::UNIX_EPOCH),
        "Not synced yet"
    );
    state.last_synced_at = Some(0);
    assert_eq!(
        calendar_detail(&state, EpochMs::new(90_000).unwrap()),
        "Synced 1m ago"
    );
}

#[test]
fn whisper_options_label_like_web() {
    let groups = whisper_options();
    let base = groups[0]
        .options
        .iter()
        .find(|o| o.value == "base_en")
        .expect("base model");
    assert_eq!(base.label, "Base (English), balanced, default (150 MB)");
    assert_eq!(
        whisper_model_for_key("large_v3_turbo"),
        Some(WhisperModel::LargeV3Turbo)
    );
    assert_eq!(whisper_model_for_key("nope"), None);
}
