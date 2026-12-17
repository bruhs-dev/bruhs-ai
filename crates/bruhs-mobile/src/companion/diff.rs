//! Unified diff pages can begin halfway through a hunk. Only display a line
//! number once a complete header has given us its position.
use super::*;
use bruhs_ui::zoom::px as scaled;

use bruhs_ui::text::diff::{file_header, Hunk};

pub(super) fn page(text: &str) -> AnyElement {
    let mut view = div()
        .id("page-text")
        .role(Role::Label)
        .aria_label(text.to_owned())
        .rounded(px(12.))
        .overflow_hidden()
        .bg(theme::longan_900())
        .font_family(theme::FontFace::Code)
        .line_height(relative(1.5))
        .text_size(scaled(13.))
        .py_1();
    // A pathological page of one-character lines should not allocate thousands of views.
    if text.lines().take(401).count() > 400 {
        return view
            .p_3()
            .child(super::render::diff_text(text))
            .into_any_element();
    }
    let mut hunk = Hunk::default();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let number = hunk.advance(line);
        if let Some(path) = file_header(line, &mut lines) {
            view = view.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(super::tools::glyph(
                        bruhs_ui::icons::FILE_DIFF,
                        16.,
                        theme::rambutan_400(),
                    ))
                    .child(div().flex_1().min_w_0().child(path.to_owned())),
            );
            continue;
        }
        let file = line.starts_with("diff --git ")
            || (number.is_none() && (line.starts_with("+++ ") || line.starts_with("--- ")));
        let color = if file {
            theme::rambutan_300()
        } else if line.starts_with("@@") {
            theme::blueberry_300()
        } else if line.starts_with('+') {
            theme::pandan_300()
        } else if line.starts_with('-') {
            theme::lychee_300()
        } else {
            theme::rambutan_200()
        };
        let row = div()
            .flex()
            .px_2()
            .py(px(2.))
            .gap_2()
            .text_color(color)
            .when(!file && line.starts_with(['+', '-', '@']), |r| {
                r.bg(color.opacity(0.10))
            })
            .when(file, |r| r.font_weight(FontWeight::SEMIBOLD).py_1())
            .when_some(number, |r, n| {
                r.child(
                    div()
                        .flex_none()
                        .min_w(px(28.))
                        .text_right()
                        .text_color(theme::rambutan_400())
                        .child(n.to_string()),
                )
            })
            .child(div().flex_1().min_w_0().child(line.to_owned()));
        view = view.child(row);
    }
    view.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{file_header, Hunk};

    #[test]
    fn compact_only_complete_same_path_headers() {
        let mut lines = "index 012..456 100644\n--- a/x\n+++ b/x\n@@ -1 +1 @@".lines();
        assert_eq!(file_header("diff --git a/x b/x", &mut lines), Some("x"));
        assert_eq!(lines.next(), Some("@@ -1 +1 @@"));
        for raw in ["--- a/x", "--- a/x\n+++ b/y", "old mode 100644"] {
            let mut lines = raw.lines();
            assert_eq!(file_header("diff --git a/x b/x", &mut lines), None);
            assert!(lines.eq(raw.lines()));
        }
    }

    #[test]
    fn numbers_begin_at_a_hunk_and_follow_each_side() {
        let mut h = Hunk::default();
        assert_eq!(h.advance("+partial"), None);
        assert_eq!(h.advance("@@ -12,2 +20,2 @@"), None);
        assert_eq!(h.advance("-old"), Some(12));
        assert_eq!(h.advance("+new"), Some(20));
        assert_eq!(h.advance(" same"), Some(21));
        assert_eq!(h.advance("diff --git a/b b/b"), None);
        assert_eq!(h.advance("--- a/b"), None);
    }
}
