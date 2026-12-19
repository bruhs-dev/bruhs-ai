use super::Catalog;

#[gpui::test]
fn empty_notice_archive_has_no_search(cx: &mut gpui::TestAppContext) {
    use super::{theme, Language, LicenseBrowser};
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipWriter};

    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file("notices.json", SimpleFileOptions::default())
        .unwrap();
    archive.write_all(br#"{"entries":[],"texts":[]}"#).unwrap();
    let empty = Catalog::from_zip(&archive.finish().unwrap().into_inner()).unwrap();

    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let (browser, cx) =
        cx.add_window_view(|window, cx| LicenseBrowser::new(Language::En, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("licenses-search").is_some());

    browser.update(cx, |view, cx| {
        view.catalog = Some(empty);
        view.filter(cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("licenses-search").is_none(),
        "empty notice archive still offers search"
    );
    assert!(cx.debug_bounds("licenses-empty").is_some());
}

#[gpui::test]
fn notice_search_recovers_from_no_matches_and_read_errors(cx: &mut gpui::TestAppContext) {
    use super::{theme, Language, LicenseBrowser};

    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let (browser, cx) =
        cx.add_window_view(|window, cx| LicenseBrowser::new(Language::De, window, cx));
    cx.run_until_parked();
    let search = cx.debug_bounds("licenses-search").unwrap();
    cx.simulate_click(search.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("absent-fixture-62de");
    cx.run_until_parked();
    assert!(cx.debug_bounds("licenses-no-match").is_some());
    assert!(cx.debug_bounds("licenses-empty").is_none());

    browser.update_in(cx, |view, window, cx| {
        assert!(view.escape_search(window, cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("licenses-no-match").is_none());
    assert!(cx.debug_bounds("license-notice-0").is_some());

    browser.update(cx, |view, cx| {
        view.catalog = None;
        view.error = Some(Catalog::from_zip(b"broken").err().unwrap());
        view.filter(cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("licenses-empty").is_none());
    assert!(cx.debug_bounds("licenses-search").is_none());
    let retry = cx.debug_bounds("licenses-retry").unwrap();
    cx.simulate_click(retry.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("license-notice-0").is_some());
    assert!(cx.debug_bounds("licenses-retry").is_none());
}
