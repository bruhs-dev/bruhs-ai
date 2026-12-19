use super::super::{desktop_assistant_content_blocks_while, DesktopAssistantContentBlock};

const OPEN: &str = "Diagram:\n\n```mermaid\ngraph TD\nA-->B";

fn has_mermaid(blocks: &[DesktopAssistantContentBlock]) -> bool {
    blocks
        .iter()
        .any(|block| matches!(block, DesktopAssistantContentBlock::Mermaid(_)))
}

#[test]
fn an_unclosed_mermaid_fence_is_not_rendered_while_streaming() {
    let blocks = desktop_assistant_content_blocks_while(OPEN, true);
    assert!(!has_mermaid(&blocks), "{blocks:?}");
    assert!(blocks.iter().any(|block| matches!(
        block,
        DesktopAssistantContentBlock::Markdown(text) if text.contains("A-->B")
    )));
}

#[test]
fn a_closed_mermaid_fence_renders_while_streaming() {
    let closed = format!("{OPEN}\n```\n\nMore text");
    assert!(has_mermaid(&desktop_assistant_content_blocks_while(
        &closed, true
    )));
}

#[test]
fn a_finished_message_renders_its_unclosed_fence_as_before() {
    assert!(has_mermaid(&desktop_assistant_content_blocks_while(
        OPEN, false
    )));
}
