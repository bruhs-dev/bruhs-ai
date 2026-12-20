use super::*;
use bruhs_models::logic::composer_text::LARGE_PASTE_BYTES;
use peel::{ImageFormat, PastedImage, Shortcut, Transfer};

fn paste(ui: &mut Session<impl App>, plain: bool, draft: &str, at: std::ops::Range<usize>) -> bool {
    let draft = draft.to_owned();
    ui.press_shortcut(
        Shortcut::character('v', plain, false),
        Some("draft"),
        9,
        false,
        move |_| Some((draft.clone(), at.clone())),
    )
}

fn upload_all(ui: &mut Session<impl App>) {
    while let Some(job) = work(ui).pop() {
        assert!(ui.complete(job.run().unwrap()));
    }
}

fn file_name(ui: &Session<impl App>) -> String {
    ui.node("file-name").unwrap().control.name().to_owned()
}

#[test]
fn a_short_paste_inserts_at_the_caret() {
    let (mut ui, _) = window_with_store(Some(test_store()));
    ui.set_clipboard_reader(|| Some("big ".into()));
    assert!(ui.input("draft", Input::Edit("a cat".into())));
    assert!(paste(&mut ui, false, "a cat", 2..2));
    assert_eq!(draft(&ui), "a big cat");
    assert!(ui.node("file-name").is_none());
}

#[test]
fn a_large_paste_becomes_a_text_attachment_unless_pasted_plain() {
    let large = "x".repeat(LARGE_PASTE_BYTES);
    let (mut ui, log) = window_with_store(Some(test_store()));
    let text = large.clone();
    ui.set_clipboard_reader(move || Some(text.clone()));
    assert!(ui.input("draft", Input::Edit("see".into())));
    assert!(paste(&mut ui, false, "see", 3..3));
    assert_eq!(draft(&ui), "see", "the paste stays out of the draft");
    assert!(file_name(&ui).contains("paste.txt"));
    assert!(paste(&mut ui, false, "see", 3..3));
    assert!(file_name(&ui).contains("paste-2.txt"));
    upload_all(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert!(prompt.starts_with("see\n\nAttached: paste.txt\nAttached: paste-2.txt"));
    assert!(
        prompt.ends_with(
            "Read these text files if you need the pasted text\n\
             paste.txt private/paste.txt\npaste-2.txt private/paste-2.txt"
        ),
        "GPUI's paste wording: {prompt}"
    );
    assert!(!prompt.contains("Read these attached files"));
    assert!(paste(&mut ui, true, "", 0..0));
    assert_eq!(draft(&ui), large, "Shift pastes inline");
}

fn pasted(ui: &Session<Sidebar>) -> usize {
    ui.model().live.as_ref().unwrap().pasted_text.len()
}

#[test]
fn pasted_text_files_are_forgotten_once_sent_or_removed() {
    let large = "x".repeat(LARGE_PASTE_BYTES);
    let mut ui = Session::new(test_model(Some(test_store())).0, 1280., 740.);
    ui.set_clipboard_reader(move || Some(large.clone()));
    assert!(ui.input("draft", Input::Edit("see".into())));
    assert!(paste(&mut ui, false, "see", 3..3));
    upload_all(&mut ui);
    assert_eq!(pasted(&ui), 1);
    assert!(ui.input("remove-file", Input::Activate));
    assert_eq!(pasted(&ui), 0, "a removed paste is forgotten");
    assert!(paste(&mut ui, false, "see", 3..3));
    upload_all(&mut ui);
    assert_eq!(pasted(&ui), 1);
    assert!(ui.input("send", Input::Activate));
    assert_eq!(pasted(&ui), 0, "a sent paste is forgotten");
}

#[test]
fn copied_files_and_images_attach_instead_of_their_text() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    ui.set_clipboard_reader(|| Some("notes.md".into()));
    let files = vec![path];
    ui.set_transfer_reader(move || Transfer {
        files: files.clone(),
        image: None,
    });
    assert!(paste(&mut ui, false, "", 0..0));
    assert_eq!(draft(&ui), "");
    assert!(file_name(&ui).contains("notes.md"));
    ui.set_transfer_reader(|| Transfer {
        files: Vec::new(),
        image: Some(PastedImage {
            bytes: vec![1, 2, 3],
            format: ImageFormat::Jpeg,
        }),
    });
    assert!(paste(&mut ui, true, "", 0..0));
    assert!(file_name(&ui).contains("paste.jpg"));
    upload_all(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert!(prompt.contains("Read these attached files\nnotes.md private/notes.md"));
    assert!(prompt.contains("paste.jpg private/paste.jpg"));
    assert!(!prompt.contains("pasted text"), "copied files are uploads");
}

#[test]
fn without_uploads_paste_stays_native() {
    let (mut ui, _) = window_with_store(None);
    ui.set_clipboard_reader(|| Some("text".into()));
    assert!(!paste(&mut ui, false, "", 0..0));
    assert_eq!(draft(&ui), "");
}

#[test]
fn a_composer_without_an_upload_store_takes_no_file_drops() {
    let (mut ui, _) = window_with_store(None);
    assert!(!ui.in_drop_zone("draft"));
    let bounds = ui.node("draft").unwrap().bounds;
    let (x, y) = (bounds.x + 4., bounds.y + 4.);
    assert_eq!(ui.drop_zone_at(x, y), None);
    assert!(!ui.drag_files(Some((x, y))), "no highlight to paint");
    assert!(ui
        .backgrounds()
        .iter()
        .all(|fill| fill.color != crate::appearance::drop_ring()));
}

#[test]
fn files_dropped_on_the_composer_attach_and_highlight_it() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("drop.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, _) = window_with_store(Some(test_store()));
    assert!(ui.in_drop_zone("draft"));
    let bounds = ui.node("draft").unwrap().bounds;
    let (x, y) = (bounds.x + 4., bounds.y + 4.);
    assert_eq!(ui.drop_zone_at(x, y), Some("composer"));
    assert_eq!(ui.drop_zone_at(4., 4.), None, "the sidebar takes no files");
    let resting: Vec<_> = ui.backgrounds().iter().map(|fill| fill.color).collect();
    assert!(ui.drag_files(Some((x, y))));
    let over: Vec<_> = ui.backgrounds().iter().map(|fill| fill.color).collect();
    let ring = crate::appearance::drop_ring();
    let fill = crate::appearance::drop_fill();
    assert!(over.contains(&ring) && over.contains(&fill));
    assert!(!resting.contains(&ring) && !resting.contains(&fill));
    assert!(ui.drop_files(x, y, vec![path]));
    assert!(
        ui.backgrounds().iter().all(|after| after.color != ring),
        "the highlight clears on drop"
    );
    assert!(file_name(&ui).contains("drop.txt"));
}

#[test]
fn rich_composer_wraps_paste_and_restores_the_caret_inside_code() {
    let (mut ui, _) = window_with_store(Some(test_store()));
    ui.set_clipboard_reader(|| Some("one".into()));
    assert!(ui.shortcut(Shortcut::character('e', false, false), Some("draft")));
    assert!(paste(&mut ui, false, "", 0..0));
    assert_eq!(draft(&ui), "`one`");
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(4..4))));
}
