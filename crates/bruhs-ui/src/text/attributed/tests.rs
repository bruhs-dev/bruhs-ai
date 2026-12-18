use super::*;
use crate::text::{TextFormat, TextPosition, TextViewState};
use crate::tokens::{ThemeFamily, ThemeMode};

fn prose() -> Prose {
    Prose {
        palette: *ThemeFamily::Bruhs.palette(ThemeMode::Dark),
        body: TextStyle::default(),
        heading: Font::Bold,
        strong: Font::Bold,
        emphasis: Font::System,
        strong_emphasis: Font::Bold,
        code: Font::Monospace,
        layout: None,
    }
}

#[test]
fn streamed_markdown_matches_a_full_parse_at_every_split() {
    let expand = |snapshot: &peel::TextSnapshot| {
        let mut styles = vec![None; snapshot.utf16_len()];
        for run in snapshot.runs() {
            styles[run.utf16].fill(Some(run.style));
        }
        styles
    };
    for suffix in [
        "\n\n# New\n\nCafé 🍊 with **bold** and `code`",
        "\n\n> quote\n> more\n\nEnd",
        "\n\n- task\n  - nested\n\nTail",
        "\n\n```rs\nlet n = 1;\n```\n\nMore",
        "\n\n<!-- hidden -->\n\n&amp;\n\nBody",
        "\n\n[id]: /new\n\n[ref][id]",
        "\n\n[existing][from-prefix]",
        "\n---\n\nnext",
        "\n|---|\n|row|",
        "\n\n\n\nIndented  \nline",
        "\r\n\r\nTitle",
        " more\n\nNext",
    ] {
        for split in suffix.char_indices().map(|(i, _)| i) {
            let mut source = String::from("[ref][id]\n\n[from-prefix]: /old\n\nAnchor");
            let mut stream = prose().stream(&source);
            for chunk in [&suffix[..split], &suffix[split..]] {
                source.push_str(chunk);
                if !stream.try_append(chunk) {
                    stream = prose().stream(&source);
                }
                let actual = stream.snapshot();
                let fresh = prose()
                    .render(&super::super::document::parse_markdown(&source))
                    .snapshot();
                assert_eq!(actual.text(), fresh.text(), "{suffix:?} at {split}");
                assert!(expand(&actual) == expand(&fresh), "{suffix:?} at {split}");
            }
        }
    }
}

#[test]
fn native_text_matches_selection_without_markup_or_padding() {
    let mut state = TextViewState::new(
        TextFormat::Markdown,
        "**café** 🍊 `cargo` ~~old~~ [site](https://example.org) [bad](javascript:alert)",
    );
    let snapshot = prose().render(state.document()).snapshot();
    let text = snapshot.text();
    assert_eq!(text, "café 🍊 cargo old site bad");
    let end = TextPosition {
        segment: 0,
        offset: state.document().segments[0].len(),
    };
    assert!(state.select(end, TextPosition::default()));
    assert_eq!(state.selected_text(), text);
    let runs = snapshot.runs();
    let style = |s: &str| {
        runs.iter()
            .find(|r| text[r.bytes.clone()].contains(s))
            .unwrap()
            .style
    };
    assert!(style("café").font == Font::Bold);
    assert!(style("cargo").font == Font::Monospace);
    assert!(style("old").strikethrough);
    assert!(style("site").underline);
    assert!(!style("bad").underline);
}

#[test]
fn reparse_drops_a_selection_when_closing_markup_rewrites_text() {
    let mut state = TextViewState::new(TextFormat::Markdown, "é **bold");
    let start = TextPosition::default();
    let position = |offset| TextPosition { segment: 0, offset };
    assert!(!state.select(start, position(1)));
    assert!(state.select(start, position(5)));
    assert!(state.replace("é **bold**"));
    assert_eq!(state.selected_range(), None);
    assert_eq!(prose().render(state.document()).snapshot().text(), "é bold");
}
