use super::super::marks::tests::Page;
use crate::{Paragraph, Trailing};

fn file() -> Paragraph {
    Paragraph {
        inset: 42,
        first_line_inset: Some(22),
        marker_gap: Some(13),
        end_inset: 20,
        trailing: Some(Trailing {
            end: 22,
            gap: Some(8),
        }),
        line_height: 29,
        line_halves: 58,
        ..Paragraph::default()
    }
}

fn end(page: &Page, needle: &str) -> f64 {
    let rect = page.text(needle);
    rect.origin.x + rect.size.width
}

#[test]
fn counts_after_a_marked_path_follow_the_trailing_edge() {
    let page = Page::new(
        600.,
        &[
            ("M\tsrc/fruit.rs\t+2 -1\n", file()),
            ("A\tb.md\t+3 -0", file()),
        ],
    );
    for width in [600., 300., 800.] {
        page.resize(width);
        assert!((page.text("src").origin.x - 42.).abs() < 0.01);
        for counts in ["+2 -1", "+3 -0"] {
            assert!(
                (end(&page, counts) - (width - 22.)).abs() < 0.01,
                "at {width}"
            );
        }
        assert_eq!(page.text("src").origin.y, page.text("+2").origin.y);
    }
}

#[test]
fn the_gap_sets_the_spaces_after_the_tab_and_no_others() {
    let page = Page::new(600., &[("M\ta b.rs\t+2 -1", file())]);
    let plain = Page::new(600., &[("a b.rs", Paragraph::default())]);
    let (added, removed) = (page.text("+2"), page.text("-1"));
    let gap = removed.origin.x - added.origin.x - added.size.width;
    assert!((gap - 8.).abs() < 0.01, "a gap of {gap}");
    assert_eq!(
        page.text("a b.rs").size.width,
        plain.text("a b.rs").size.width
    );
}

#[test]
fn counts_beside_a_wrapped_path_stay_together_inside_the_column() {
    let path = "crates/orchard/src/very/long/folder/names/that/wrap/fruit.rs";
    let page = Page::new(600., &[(&format!("M\t{path}\t+20 -11"), file())]);
    for width in (150..420).step_by(7) {
        page.resize(width.into());
        assert_eq!(
            page.text("+20").origin.y,
            page.text("-11").origin.y,
            "split at {width}"
        );
        assert!(end(&page, "-11") <= f64::from(width) - 19.9, "at {width}");
        let name = page.text("fruit.rs");
        let counts = page.text("+20");
        assert!(
            counts.origin.y > name.origin.y || counts.origin.x >= name.origin.x + name.size.width,
            "overlap at {width}"
        );
    }
}

#[test]
fn a_paragraph_without_a_trailing_edge_keeps_its_tabs() {
    let plain = Paragraph {
        trailing: None,
        ..file()
    };
    let page = Page::new(600., &[("M\tsrc/fruit.rs +2", plain)]);
    let before = super::style_at(&page.storage, 0)
        .unwrap()
        .tabStops()
        .count();
    page.resize(300.);
    let after = super::style_at(&page.storage, 0)
        .unwrap()
        .tabStops()
        .count();
    assert_eq!((before, after), (1, 1));
}
