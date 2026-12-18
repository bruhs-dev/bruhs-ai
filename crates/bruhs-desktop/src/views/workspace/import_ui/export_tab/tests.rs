use super::{done_line, imports_here, reading_progress};
use bruhs_models::imports::reading_line;
use bruhs_models::logic::portable::ImportSource;

#[test]
fn import_all_names_each_source() {
    use ImportSource::{ChatGpt, Grok};
    assert_eq!(
        done_line(&[Grok, ChatGpt, ChatGpt]).as_deref(),
        Some("Imported 2 chats from ChatGPT. Imported 1 chat from Grok.")
    );
    assert_eq!(done_line(&[]), None);
}

#[test]
fn the_rows_follow_which_imports_are_here_not_how_many() {
    let before = imports_here(["grok:g1", "chatgpt:c1"]);
    // The same keys in another order are the same threads.
    assert_eq!(imports_here(["chatgpt:c1", "grok:g1"]), before);
    // One imported thread deleted and another imported between two
    // draws: the counts match, the rows must not stay as they were.
    let after = imports_here(["grok:g1", "chatgpt:c2"]);
    assert_eq!(after.0, before.0);
    assert_ne!(after, before);
    assert_eq!(imports_here([]), (0, 0));
}

#[test]
fn the_reading_line_changes_with_the_files_done() {
    let mut last = None;
    assert_eq!(
        reading_progress(&mut last, 0, 2, 0),
        Some(reading_line(0, 2, 0))
    );
    assert_eq!(reading_progress(&mut last, 0, 2, 40), None);
    assert_eq!(
        reading_progress(&mut last, 1, 2, 80),
        Some(reading_line(1, 2, 80))
    );
}
