use super::*;
use crate::scroll::ScrollableElement;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, point, px, Context, InteractiveElement, IntoElement, Modifiers, MouseButton,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window,
};

struct ScrollbarHarness {
    scroll: ScrollHandle,
    horizontal: bool,
}

impl Render for ScrollbarHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .id("scrollbar-fixture")
            .debug_selector(|| "scrollbar-fixture".to_string())
            .w(px(160.0))
            .h(px(120.0))
            .flex()
            .when(self.horizontal, |el| el.overflow_x_scroll())
            .when(!self.horizontal, |el| el.flex_col().overflow_y_scroll())
            .track_scroll(&self.scroll)
            .children((0..20).map(|index| {
                div()
                    .when(self.horizontal, |el| el.w(px(40.0)))
                    .h(px(40.0))
                    .flex_shrink_0()
                    .when(index == 19, |row| {
                        row.debug_selector(|| "scrollbar-last-row".to_string())
                    })
                    .child(index.to_string())
            }))
            .when(self.horizontal, |el| el.horizontal_scrollbar(&self.scroll))
            .when(!self.horizontal, |el| el.vertical_scrollbar(&self.scroll))
    }
}

#[gpui::test]
fn themed_scrollbar_drag_reveals_the_last_row(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        apply_bruhs_theme(cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| ScrollbarHarness {
        scroll: ScrollHandle::new(),
        horizontal: false,
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("scrollbar-fixture").expect("scroll area");
    let start = point(bounds.right() - px(8.0), bounds.top() + px(8.0));
    let end = point(start.x, bounds.bottom() - px(8.0));
    cx.simulate_mouse_move(start, None, Modifiers::default());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let last = cx.debug_bounds("scrollbar-last-row").expect("final row");
    assert!(last.bottom() <= bounds.bottom());
    assert!(last.top() >= bounds.top());
    view.read_with(cx, |view, _| {
        assert_eq!(view.scroll.offset().y, -view.scroll.max_offset().y);
    });
}

#[gpui::test]
fn themed_scrollbar_drag_reveals_the_last_column(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        apply_bruhs_theme(cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| ScrollbarHarness {
        scroll: ScrollHandle::new(),
        horizontal: true,
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("scrollbar-fixture").expect("scroll area");
    let start = point(bounds.left() + px(8.0), bounds.bottom() - px(8.0));
    let end = point(bounds.right() - px(8.0), start.y);
    cx.simulate_mouse_move(start, None, Modifiers::default());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let last = cx.debug_bounds("scrollbar-last-row").expect("final column");
    assert!(last.right() <= bounds.right());
    assert!(last.left() >= bounds.left());
    view.read_with(cx, |view, _| {
        assert_eq!(view.scroll.offset().x, -view.scroll.max_offset().x);
    });
}

#[gpui::test]
fn the_bruhs_theme_sets_the_surface_and_text(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        apply_bruhs_theme(cx);
        let theme = Theme::global(cx);
        assert_eq!(theme.background, longan_950());
        assert_eq!(theme.foreground, rambutan_200());
        assert_eq!(theme.font_family.as_ref(), UI_FONT_FAMILY);
    });
}

#[gpui::test]
fn light_palette_and_contrast_update_surface_and_text(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        Theme::change(ThemeMode::Light, None, cx);
        let surface = longan_950();
        let text = rambutan_200();
        assert!(surface.l > text.l);
        assert_eq!(lychee_50(), rgb(0xfef2f2).into());
        set_contrast(150, cx);
        assert!(Theme::global(cx).background.l > surface.l);
        assert!(Theme::global(cx).foreground.l < text.l);
        set_contrast(100, cx);
        Theme::change(ThemeMode::Dark, None, cx);
        assert!(longan_950().l < rambutan_200().l);
    });
}

#[test]
fn modal_ring_should_match_web_dialog_reference() {
    assert_eq!(ring_modal(), hsla(0.0, 0.0, 1.0, 0.20));
}

#[test]
fn control_surface_should_match_web_input_reference() {
    assert_eq!(control_surface(), hsla(0.0, 0.0, 1.0, 0.05));
}

#[test]
fn strong_hover_surface_should_match_web_longan_600_reference() {
    assert_eq!(longan_600(), rgb(0x594a36).into());
}

#[test]
fn base_palette_tokens_should_match_web_tailwind_reference() {
    assert_eq!(longan_950(), rgb(0x141210).into());
    assert_eq!(longan_900(), rgb(0x1d1916).into());
    assert_eq!(longan_800(), rgb(0x2f2922).into());
    assert_eq!(longan_700(), rgb(0x443a2c).into());
    assert_eq!(rambutan_100(), rgb(0xf5ede7).into());
    assert_eq!(rambutan_200(), rgb(0xede1d8).into());
    assert_eq!(rambutan_300(), rgb(0xdfcfc3).into());
    assert_eq!(rambutan_400(), rgb(0xc3afa1).into());
    assert_eq!(rambutan_500(), rgb(0xab998f).into());
    assert_eq!(rambutan_600(), rgb(0x8b7c74).into());
}

#[test]
fn warning_tokens_should_match_web_durian_reference() {
    assert_eq!(durian_100(), rgb(0xfbf0c8).into());
    assert_eq!(durian_200(), rgb(0xf6dd8c).into());
    assert_eq!(durian_300(), rgb(0xf0c450).into());
    assert_eq!(durian_400(), rgb(0xe9aa1e).into());
    assert_eq!(durian_500(), rgb(0xcd8e0d).into());
}

#[test]
fn destructive_tokens_should_match_web_button_reference() {
    assert_eq!(lychee_100(), rgb(0xfde2e1).into());
    assert_eq!(lychee_200(), rgb(0xfcc6c4).into());
    assert_eq!(lychee_300(), rgb(0xf8a09c).into());
    assert_eq!(lychee_400(), rgb(0xf06b65).into());
    assert_eq!(lychee_500(), rgb(0xdf3f37).into());
    assert_eq!(lychee_50(), rgb(0xfef2f2).into());
    assert_eq!(lychee_600(), rgb(0xbf2a23).into());
}

#[test]
fn accent_tokens_should_match_web_tailwind_reference() {
    assert_eq!(pandan_100(), rgb(0xd4f0cd).into());
    assert_eq!(pandan_300(), rgb(0x7fcc6e).into());
    assert_eq!(pandan_400(), rgb(0x5ab44a).into());
    assert_eq!(pandan_500(), rgb(0x3f9931).into());
    assert_eq!(blueberry_400(), rgb(0x5b9adf).into());
    assert_eq!(blueberry_500(), rgb(0x3a7fcb).into());
    assert_eq!(mangosteen_400(), rgb(0xa87fcc).into());
    assert_eq!(mangosteen_500(), rgb(0x8a5fb5).into());
    assert_eq!(dragonfruit_400(), rgb(0xe864a3).into());
    assert_eq!(dragonfruit_500(), rgb(0xd04388).into());
}

#[test]
fn primary_tokens_should_match_web_button_reference() {
    assert_eq!(persimmon_100(), rgb(0xfbe1cc).into());
    assert_eq!(persimmon_300(), rgb(0xf29e58).into());
    assert_eq!(persimmon_400(), rgb(0xec7f2c).into());
    assert_eq!(persimmon_500(), rgb(0xdf6815).into());
    assert_eq!(persimmon_600(), rgb(0xbd5310).into());
}

fn assert_rgba_close(actual: Hsla, expected: u32, alpha: f32) {
    let actual = actual.to_rgb();
    let expected = rgb(expected);
    for (a, e) in [
        (actual.r, expected.r),
        (actual.g, expected.g),
        (actual.b, expected.b),
        (actual.a, alpha),
    ] {
        assert!(
            (a - e).abs() <= 1.5 / 255.,
            "{actual:?} != {expected:?} @ {alpha}"
        );
    }
}

#[test]
fn role_tokens_should_match_bruhs_semantic_dark_values() {
    // longan-800 0x2f2922 mixed 90/10 with longan-700 0x443a2c.
    assert_rgba_close(surface_floating(), 0x312b23, 1.0);
    assert_rgba_close(fill(), 0xf5ede7, 0.05);
    assert_rgba_close(fill_hover(), 0xf5ede7, 0.10);
    assert_rgba_close(hairline(), 0xf5ede7, 0.10);
    assert_rgba_close(selection(), 0xdf6815, 0.24);
    assert_rgba_close(accent_soft(), 0xdf6815, 0.16);
    assert_eq!(accent_soft_text(), persimmon_200());
    assert_rgba_close(danger_soft(), 0xdf3f37, 0.16);
    assert_rgba_close(accent_soft_hover(), 0xdf6815, 0.25);
    assert_rgba_close(danger_soft_hover(), 0xdf3f37, 0.25);
    // persimmon-500 0xdf6815 and persimmon-600 0xbd5310, half and half.
    assert_rgba_close(accent_fill_active(), 0xce5e13, 1.0);
    assert_eq!(danger_soft_text(), lychee_200());
    assert_eq!(status_normal(), rgb(0x5ab44a).into());
    assert_eq!(status_warning(), rgb(0xe9aa1e).into());
    assert_eq!(status_critical(), rgb(0xf06b65).into());
}

#[gpui::test]
fn role_tokens_follow_the_light_appearance(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        Theme::change(ThemeMode::Light, None, cx);
        assert_eq!(surface_floating(), longan_900());
        assert!(surface_floating().l > longan_950().l);
        assert!((fill().a - 0.04).abs() < 1e-6);
        assert!(fill_hover().l < 0.5, "light ink is dark");
        assert!((selection().a - 0.18).abs() < 1e-6);
        assert!((accent_soft().a - 0.14).abs() < 1e-6);
        assert!((danger_soft().a - 0.12).abs() < 1e-6);
        assert!(danger_soft_text().l < 0.5);
        Theme::change(ThemeMode::Dark, None, cx);
        assert!((selection().a - 0.24).abs() < 1e-6);
    });
}

#[test]
fn tabular_nums_should_match_web_tabular_nums_reference() {
    assert_eq!(
        tabular_nums().tag_value_list(),
        [("tnum".to_string(), 1)].as_slice()
    );
}

/// Web `tabular-nums` never swaps the family; nothing on desktop should
/// fall back to the system face either.
#[test]
fn desktop_sources_should_not_name_the_system_font() {
    fn scan(dir: &std::path::Path, hits: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("source dir should be readable") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                scan(&path, hits);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && path.file_name().is_some_and(|name| name != "theme.rs")
                && !path.ends_with("theme/tests.rs")
            {
                let text = std::fs::read_to_string(&path).expect("source should read");
                if text.contains(".SystemUIFont") || text.contains("tabular_system_font") {
                    hits.push(path.display().to_string());
                }
            }
        }
    }
    let mut hits = Vec::new();
    scan(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut hits,
    );
    assert!(hits.is_empty(), "system font in {hits:?}");
}
