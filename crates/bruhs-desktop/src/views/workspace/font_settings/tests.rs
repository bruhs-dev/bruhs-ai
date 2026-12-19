use crate::theme::FontFace;
use gpui::{SharedString, TextRenderingMode};

#[gpui::test]
fn shared_and_independent_fonts_apply_to_renderers_and_persist(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |this, window, cx| {
        this.available_fonts = vec!["Menlo".into(), "Monaco".into()];
        this.select_typeface("settings-font-code", "Menlo", cx);
        for face in [FontFace::Prompt, FontFace::Code, FontFace::Terminal] {
            assert_eq!(SharedString::from(face).as_ref(), "Menlo");
        }
        this.fonts.separate = true;
        this.select_typeface("settings-font-prompt", "Monaco", cx);
        this.select_typeface("settings-font-prompt", "Does not exist", cx);
        this.fonts.smoothing = true;
        this.select_settings_option("settings-word-wrap", "on", window, cx);
        assert!(matches!(
            cx.text_rendering_mode(),
            TextRenderingMode::Grayscale
        ));
        assert!(crate::theme::wrap_code());
        assert_eq!(SharedString::from(FontFace::Prompt).as_ref(), "Monaco");
        let prefs = this.snapshot(cx).fonts.unwrap();
        this.fonts = Default::default();
        this.fonts.apply(cx);
        assert!(!crate::theme::wrap_code());
        prefs.apply(cx);
        assert_eq!(SharedString::from(FontFace::Code).as_ref(), "Menlo");
        assert!(crate::theme::wrap_code());
        this.fonts.apply(cx);
    });
}
