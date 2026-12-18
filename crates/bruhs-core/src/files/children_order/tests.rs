use super::*;

fn reference(mut entries: Vec<FileEntry>, limit: usize) -> Vec<FileEntry> {
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries.truncate(limit);
    entries
}

fn selected(entries: Vec<FileEntry>, limit: usize) -> Vec<FileEntry> {
    let mut selection = Selection::new(limit);
    for entry in entries {
        selection.push(entry).expect("fixture ordinal fits");
    }
    selection.finish()
}

#[test]
fn groups_unicode_and_stable_ties_match_every_reference_prefix() {
    let names = [
        "I", "i", "İ", "i\u{307}", "K", "K", "k", "ΟΣ", "ος", "οσ", "É", "e\u{301}", "ß", "SS",
        "😀",
    ];
    for reverse in [false, true] {
        let mut entries: Vec<_> = [false, true]
            .into_iter()
            .flat_map(|is_directory| {
                names
                    .iter()
                    .enumerate()
                    .map(move |(index, name)| FileEntry {
                        path: format!("{is_directory}/{index}"),
                        name: (*name).to_owned(),
                        is_directory,
                    })
            })
            .collect();
        if reverse {
            entries.reverse();
        }
        for limit in 0..=entries.len() + 1 {
            assert_eq!(
                selected(entries.clone(), limit),
                reference(entries.clone(), limit)
            );
        }
    }
}

#[test]
fn ties_keep_the_original_membership_at_the_500_entry_cutoff() {
    let entries: Vec<_> = (0..1001)
        .map(|index| FileEntry {
            path: format!("ordinal-{index}"),
            name: if index % 2 == 0 { "K/" } else { "k/" }.to_owned(),
            is_directory: true,
        })
        .collect();
    assert_eq!(selected(entries.clone(), 500), entries[..500]);
}

#[test]
fn late_best_entries_replace_earlier_worse_entries_without_exceeding_the_limit() {
    let entries: Vec<_> = (0..1001)
        .rev()
        .map(|index| FileEntry {
            path: format!("p{index:04}"),
            name: format!("n{index:04}"),
            is_directory: index % 3 == 0,
        })
        .collect();
    let expected = reference(entries.clone(), 500);
    let mut selection = Selection::new(500);
    for entry in entries {
        selection.push(entry).expect("fixture ordinal fits");
        assert!(
            selection.entries.len() + selection.best.as_ref().map_or(0, BinaryHeap::len) <= 500
        );
        assert!(selection.best.is_none() || selection.entries.is_empty());
    }
    assert_eq!(selection.finish(), expected);
}

#[test]
fn exhausted_read_order_fails_without_returning_a_partial_success() {
    let mut selection = Selection::new(500);
    selection.next_order = usize::MAX;
    let error = selection
        .push(FileEntry {
            path: "a".to_owned(),
            name: "a".to_owned(),
            is_directory: false,
        })
        .expect_err("ordinal overflow");
    assert_eq!(error.to_string(), "Directory entry order is exhausted.");
    assert!(selection.best.is_none());
    assert!(selection.entries.is_empty());
}
