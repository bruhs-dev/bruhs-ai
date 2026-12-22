use super::*;
use crate::logic::rich_response::{response_blocks, ResponseBlock, RESPONSE_INSTRUCTIONS};

const SAMPLE: &str = "```bruhs-choice\nTest runs\n## Before\n2 failed\n## After\nAll passed\n```";

#[test]
fn choice_provider_example_is_readable_unmodified_markdown() {
    let blocks = choice_blocks(RESPONSE_INSTRUCTIONS);
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        &RESPONSE_INSTRUCTIONS[blocks[0].range.clone()].trim_end(),
        &SAMPLE
    );
    assert_eq!(blocks[0].title, "Test runs");
    assert_eq!(
        blocks[0].views,
        [("Before", "2 failed"), ("After", "All passed")]
    );
    assert_eq!(
        response_blocks(SAMPLE, false),
        [ResponseBlock::Markdown(SAMPLE.into())]
    );
}

#[test]
fn choice_is_inert_until_closed_and_rejects_ambiguous_sections() {
    for i in 0..SAMPLE.len() {
        assert!(choice_blocks(&SAMPLE[..i]).is_empty());
    }
    for invalid in [
        format!("````md\n{SAMPLE}\n````"),
        SAMPLE
            .replace('\n', "\n> ")
            .replacen("```bruhs", "> ```bruhs", 1),
        SAMPLE.replace("## After", "## Before"),
        SAMPLE.replace("All passed", ""),
        SAMPLE.replace("## After", "# After"),
        SAMPLE.replace("Test runs", ""),
        SAMPLE.replace("Before", &"x".repeat(19)),
        SAMPLE.replace("2 failed", &"x".repeat(32768)),
        SAMPLE.replace("All passed", "ok\n## C\nok\n## D\nok\n## E\nok"),
        SAMPLE.replace("bruhs-choice", "bruhs-unknown"),
    ] {
        assert!(choice_blocks(&invalid).is_empty());
    }
}

#[test]
fn choice_supports_several_blocks_unicode_and_literal_content() {
    let second = SAMPLE
        .replace("```", "~~~")
        .replace("2 failed", "🍎\n<script>1</script>")
        .replace('\n', "\r\n");
    let source = format!("🚀\n\n{SAMPLE}\n\nMore\n\n{second}");
    let blocks = choice_blocks(&source);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].views[0].1, "🍎\r\n<script>1</script>");
}
