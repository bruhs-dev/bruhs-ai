use super::*;
#[test]
fn zen_retains_errors_and_the_final_answer_with_older_transcript_fallback() {
    assert!(Visibility::Zen.shows(ToolState::Error));
    assert!(!Visibility::HideSuccessful.shows(ToolState::Done));
    assert!(Visibility::HideSuccessful.shows(ToolState::Running));
    assert_eq!(Visibility::Zen.answer(true, "before", None), "");
    assert_eq!(Visibility::Zen.answer(false, "before後", Some(6)), "後");
    assert_eq!(
        Visibility::Zen.answer(false, "older transcript", None),
        "older transcript"
    );
}
