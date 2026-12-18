use super::*;

#[test]
fn tokens_read_compactly() {
    assert_eq!(format_tokens(950), "950");
    assert_eq!(format_tokens(1_200), "1.2k");
    assert_eq!(format_tokens(84_000), "84k");
    assert_eq!(format_tokens(1_300_000), "1.3m");
}

#[test]
fn context_percentage_clamps() {
    assert_eq!(context_percentage(50_000, 200_000), 25.0);
    assert_eq!(context_percentage(300_000, 200_000), 100.0);
    assert_eq!(context_percentage(1, 0), 0.0);
}

#[test]
fn context_window_by_provider() {
    assert_eq!(context_window_for("claude-sonnet-4-6"), 200_000);
    assert_eq!(context_window_for("gpt-5.5"), 400_000);
    assert_eq!(context_window_for("gpt-6.1-sol"), 500_000);
    assert_eq!(context_window_for(""), 200_000);
}

#[test]
fn a_reading_names_its_share_and_warns_past_ninety_percent() {
    let reading = ContextReading::new(84_000, "claude-sonnet-4-6");
    assert_eq!(reading.label(), "Context window, 42%, 84k of 200k");
    assert_eq!(reading.used_label(), "42% used");
    assert!(!reading.is_caution());
    assert!(!reading.is_warning());
    let caution = ContextReading::new(160_000, "claude-sonnet-4-6");
    assert!(caution.is_caution());
    assert!(!caution.is_warning());
    let warning = ContextReading::new(190_000, "claude-sonnet-4-6");
    assert!(!warning.is_caution());
    assert!(warning.is_warning());
    assert!(!ContextReading::new(180_000, "claude-sonnet-4-6").is_warning());
    assert!(ContextReading::new(180_000, "claude-sonnet-4-6").is_caution());
}
