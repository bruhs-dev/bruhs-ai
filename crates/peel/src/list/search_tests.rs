use super::*;

#[test]
fn a_flat_selection_survives_mapping_and_search() {
    let style = SelectionStyle {
        fill: crate::Rgb(1, 2, 3),
        radius: 6,
    };
    let plain = Rows::new([Item::new(1, "Alpha"), Item::new(2, "Beta")])
        .unwrap()
        .with_cells(32, |item, _| crate::label("title", item.label.to_string()));
    assert_eq!(plain.selection_style(), None);
    let rows = plain.with_selection(style);
    assert_eq!(rows.selection_style(), Some(style));
    let mapped = rows.map_items(|item| Item::new(item.id, format!("{} again", item.label)));
    assert_eq!(mapped.selection_style(), Some(style));
    let mut search = mapped.searchable(|text| text.to_lowercase(), |item| item.label.to_string());
    assert!(search.set_query("beta"));
    assert_eq!(search.rows().items().len(), 1);
    assert_eq!(search.rows().selection_style(), Some(style));
}

#[test]
fn archive_style_search_preserves_cells_and_commands() {
    use std::sync::atomic::AtomicUsize;
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let button = RowButton {
        key: "act",
        width: 40,
        icon: None,
    };
    let rows = Rows::with_buttons(
        [
            Item::new(5, "First"),
            Item::new(9, "Second row").context_menu([RowCommand {
                key: "act",
                label: "Act".into(),
            }]),
        ],
        [button],
    )
    .unwrap()
    .with_variable_cells(
        32,
        |item| u16::try_from(item.id).expect("fixture id") * 10,
        |item, _| crate::label("title", item.label.to_string()),
    );
    assert_eq!(rows.cell_height_at(0), Some(50));
    assert_eq!(rows.cell_height_at(1), Some(90));
    let mut search = rows.clone().searchable(
        |text| {
            CALLS.fetch_add(1, Ordering::Relaxed);
            text.trim().to_lowercase()
        },
        |item| format!("Group {}", item.label),
    );
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
    assert!(search.set_query("row GROUP"));
    assert_eq!(CALLS.load(Ordering::Relaxed), 3);
    let found = search.rows().clone();
    assert_eq!(found.position(9), Some(0));
    assert_eq!(found.position(5), None);
    assert_eq!(found.cell_height_at(0), Some(90));
    assert_eq!(found.buttons()[0].key, "act");
    assert_eq!(found.items()[0].commands.as_ref().unwrap()[0].key, "act");
    assert!(!search.set_query("second"));
    assert!(found.same_snapshot(search.rows()));
    assert_eq!(CALLS.load(Ordering::Relaxed), 4);
    assert!(search.set_query("absent"));
    assert!(search.rows().items().is_empty());
    assert!(search.set_query("group"));
    assert!(search.is_filtering());
    assert!(rows.same_snapshot(search.rows()));
    assert!(!search.set_query("  "));
    assert!(!search.is_filtering());
    assert_eq!(CALLS.load(Ordering::Relaxed), 7);
    assert!(search.set_query("row"));
    assert!(!search.remove(77));
    assert!(search.remove(5));
    assert_eq!(search.rows().position(9), Some(0));
    assert!(!search.set_query(""));
    assert_eq!(search.rows().cell_height_at(0), Some(90));
    assert!(search.remove(9));
    assert!(search.rows().items().is_empty());
    assert_eq!(CALLS.load(Ordering::Relaxed), 9);
    assert_eq!(rows.position(9), Some(1));
    assert_eq!(found.position(9), Some(0));
}

#[test]
fn a_title_face_survives_mapping_search_and_a_dragged_row() {
    let rows = Rows::new([Item::new(1, "Alpha"), Item::new(2, "Beta")])
        .unwrap()
        .with_title_font(crate::Font::Bold);
    let mapped = rows.map_items(Clone::clone);
    let mut search = rows
        .clone()
        .searchable(|text| text.to_lowercase(), |item| item.label.to_string());
    assert!(search.set_query("beta"));
    for kept in [&mapped, search.rows(), &rows.excluding(0)] {
        assert_eq!(
            kept.title_font(),
            Some(crate::Font::Bold),
            "a copied list lost its title face"
        );
    }
}
