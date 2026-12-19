use super::*;

fn state(source: &str) -> TextViewState {
    TextViewState::new(TextFormat::Markdown, source)
}

#[test]
fn selected_text_spans_segments_with_newlines() {
    let mut state = state("first para\n\nsecond para");
    state.selection = Some((
        TextPosition {
            segment: 0,
            offset: 6,
        },
        TextPosition {
            segment: 1,
            offset: 6,
        },
    ));
    assert_eq!(state.selected_text(), "para\nsecond");
}

#[test]
fn a_code_chip_copies_without_its_padding() {
    let mut state = state("run `cargo` now");
    let len = state.document.segments[0].len();
    state.selection = Some((
        TextPosition {
            segment: 0,
            offset: 0,
        },
        TextPosition {
            segment: 0,
            offset: len,
        },
    ));
    assert_eq!(state.selected_text(), "run cargo now");
}

#[test]
fn appending_keeps_the_selection_and_replacing_drops_it() {
    let mut state = state("one");
    let sel = (
        TextPosition {
            segment: 0,
            offset: 0,
        },
        TextPosition {
            segment: 0,
            offset: 3,
        },
    );
    state.selection = Some(sel);
    state.replace("one two");
    assert_eq!(state.selection, Some(sel));
    state.replace("different");
    assert_eq!(state.selection, None);
}

#[test]
fn a_streamed_document_matches_a_fresh_parse() {
    let text = "- a\n- b\n\n```rust\nfn x() {}\n```\n\n[l][r]\n\n[r]: /x\n";
    let mut streamed = state("");
    for (ix, _) in text.char_indices() {
        streamed.replace(&text[..ix]);
    }
    streamed.replace(text);
    assert_eq!(*streamed.document, *state(text).document);
}
