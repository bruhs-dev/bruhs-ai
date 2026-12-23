use super::*;

#[test]
fn list_supplemental_text_stays_on_the_title_line() {
    let item = Item::new(7, "Café").detail("Garden").trailing("5m");
    assert_eq!(item.display_text("\n"), "Café, 5m\nGarden");
    assert_eq!(item.display_text(", "), "Café, 5m, Garden");
    let marked = item.clone().leading("☑");
    assert_eq!(&*marked.label, "Café");
    assert_eq!(marked.display_text("\n"), "☑  Café, 5m\nGarden");
    assert_eq!(item.trailing("").display_text("\n"), "Café\nGarden");
}

#[test]
fn list_status_survives_without_image_support() {
    static PROJECT: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "",
    };
    static PIN: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "Pinned",
    };
    let row = Item::new(1, "Title")
        .detail("Project")
        .detail_icons(&PROJECT, Some(&PIN));
    assert_eq!(row.display_text("\n"), "Title\nProject, Pinned");
    assert_eq!(
        row.detail_icons(&PROJECT, None).display_text("\n"),
        "Title\nProject"
    );
}

#[test]
fn list_footer_follows_the_detail_in_text() {
    static MARK: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "Claude",
    };
    let row = Item::new(1, "Title").detail("Project");
    assert_eq!(
        row.clone()
            .footer("Sonnet 4.6", Some(&MARK))
            .display_text("\n"),
        "Title\nProject, Claude, Sonnet 4.6"
    );
    assert_eq!(
        Item::new(2, "Title")
            .footer("Sonnet", None)
            .display_text("\n"),
        "Title\nSonnet"
    );
    assert_eq!(
        row.clone()
            .footer("Sonnet 4.6", Some(&MARK))
            .footer_lead("main")
            .footer_max(138)
            .display_text("\n"),
        "Title\nProject, main, Claude, Sonnet 4.6"
    );
    let empty = row.footer("", Some(&MARK));
    assert!(empty.footer.is_none() && empty.footer_icon.is_none());
    assert_eq!(empty.detail_text().as_deref(), Some("Project"));
}

#[cfg(all(feature = "native", target_os = "macos"))]
#[test]
fn list_plain_checks_keep_the_outlined_selection_through_edits() {
    let rows = Rows::new([Item::new(1, "a.rs").checked(false), Item::new(2, "b.rs")])
        .expect("unique rows")
        .with_cells(30, |item, _| crate::label("cell", item.label.as_ref()));
    assert!(rows.fills_check_selection() && !rows.plain_checks());
    let plain = rows.with_plain_checks();
    assert!(!plain.fills_check_selection() && plain.plain_checks());
    let edited = plain.map_items(|item| item.clone().leading("Changed"));
    assert!(edited.plain_checks() && edited.excluding(0).plain_checks());
    assert_eq!(edited.cell_height(), Some(30));
}

#[test]
fn full_width_cells_survive_edits_and_later_templates() {
    let rows = Rows::new([Item::new(1, "a"), Item::new(2, "b")])
        .expect("unique rows")
        .with_cells(30, |item, _| crate::label("cell", item.label.as_ref()));
    assert!(!rows.full_width_cells());
    let wide = rows.with_full_width_cells();
    assert!(wide.full_width_cells());
    let edited = wide.map_items(|item| item.clone().leading("Changed"));
    assert!(edited.full_width_cells() && edited.excluding(0).full_width_cells());
    let selected = edited.with_selection(SelectionStyle {
        fill: crate::Rgb(1, 2, 3),
        radius: 4,
    });
    assert!(selected.full_width_cells());
    assert_eq!(selected.cell_height(), Some(30));
}

#[test]
fn list_leading_band_stays_above_whichever_row_comes_first() {
    let rows = Rows::new((1..=3).map(|id| Item::new(id, format!("Row {id}"))))
        .expect("unique rows")
        .with_variable_cells(
            20,
            |_| 20,
            |item, _| crate::label("cell", item.label.as_ref()),
        )
        .with_headers(|item| if item.id == 2 { 6 } else { 0 })
        .with_cards(CardStyle {
            fill: crate::Rgb(0, 0, 0),
            ring: crate::Rgb(0, 0, 0),
            divider: crate::Rgb(0, 0, 0),
            radius: 4,
            max_width: 0,
            margin: 0,
        })
        .with_leading(30)
        .with_menu_mark(8, 16);
    assert_eq!(rows.cell_height_at(0), Some(50));
    assert_eq!(rows.header_height_at(0), 30);
    assert_eq!(rows.cell_height_at(1), Some(20));
    assert_eq!(rows.header_height_at(1), 6);
    assert!(rows.card_at(0).is_some_and(|card| card.first));
    let mut search = rows
        .clone()
        .searchable(str::to_lowercase, |item| item.label.to_string());
    search.set_query("row 2");
    let filtered = search.rows();
    assert_eq!(filtered.items().len(), 1);
    assert_eq!(filtered.cell_height_at(0), Some(50));
    assert_eq!(filtered.header_height_at(0), 36);
    let mapped = filtered.map_items(Item::clone);
    assert_eq!(mapped.header_height_at(0), 36);
    assert_eq!(mapped.menu_mark, Some((8, 16)));
    assert!(!mapped.same_snapshot(&rows));
}

#[test]
fn status_keeps_the_trailing_note_as_its_name_and_danger_marks_commands() {
    let item = Item::new(1, "Thread").status(crate::Rgb(1, 2, 3), "Working");
    assert_eq!(item.status, Some(crate::Rgb(1, 2, 3)));
    assert_eq!(item.trailing.as_deref(), Some("Working"));
    let rows = Rows::new([item]).unwrap();
    assert_eq!(rows.danger_ink("delete"), None);
    let rows = rows.with_danger(crate::Rgb(9, 0, 0), &["delete"][..]);
    assert_eq!(rows.danger_ink("delete"), Some(crate::Rgb(9, 0, 0)));
    assert_eq!(rows.danger_ink("archive"), None);
    let plain = Rows::new([Item::new(1, "Thread")]).unwrap();
    assert!(!rows.same_snapshot(&plain.with_danger(crate::Rgb(0, 0, 0), &["delete"][..])));
}

#[test]
fn stepping_past_headers_stays_put_at_the_ends() {
    let rows = Rows::new([
        Item::new(1, "Working (1)").disclosure(true),
        Item::new(2, "A"),
        Item::new(3, "Settled (1)").disclosure(false),
    ])
    .unwrap();
    assert_eq!(rows.step_past_headers(1, true), 2);
    assert_eq!(rows.step_past_headers(1, false), 2);
    assert_eq!(rows.step_past_headers(0, false), 2);
    assert_eq!(rows.next_header(None, false), Some(1));
    assert_eq!(rows.next_header(None, true), Some(3));
    assert_eq!(rows.next_header(Some(1), false), Some(3));
}

#[test]
fn list_detail_end_preserves_the_value_and_icon_before_badges_and_footers() {
    static FOLDER: SvgIcon = SvgIcon {
        bytes: b"",
        alt: "",
    };
    static BRANCH: SvgIcon = SvgIcon {
        bytes: b"",
        alt: "Branch",
    };
    static PIN: SvgIcon = SvgIcon {
        bytes: b"",
        alt: "Pinned",
    };
    let row = Item::new(1, "Review")
        .detail("Café")
        .detail_icons(&FOLDER, Some(&PIN))
        .detail_end("feature/整理", Some(&BRANCH), 55)
        .footer("Done", None);
    assert_eq!(
        row.display_text("\n"),
        "Review\nCafé, Branch, feature/整理, Pinned, Done"
    );
    assert_eq!(
        row.detail_end("", Some(&BRANCH), 55).display_text(", "),
        "Review, Café, Pinned, Done"
    );
}

#[test]
fn list_button_placement_and_hover_invalidate_only_the_styled_snapshot() {
    let rows = Rows::with_buttons(
        [Item::new(1, "Hello")],
        [RowButton {
            key: "up",
            width: 24,
            icon: None,
        }],
    )
    .unwrap();
    let leading = rows.clone().with_leading_buttons(1);
    assert!(!rows.same_snapshot(&leading));
    assert!(leading.same_snapshot(&rows.clone().with_leading_buttons(10)));
    let hovered = leading.clone().with_hover_fill(crate::Rgb(1, 2, 3));
    assert!(!leading.same_snapshot(&hovered));
    assert!(hovered.same_snapshot(&hovered.clone()));
    assert!(std::ptr::eq(rows.items(), hovered.items()));
}

#[test]
fn static_headings_are_skipped_by_selection_navigation_and_search() {
    let rows = Rows::new([
        Item::new(1, "First").disclosure(true).heading(),
        Item::new(2, "Thread A"),
        Item::new(3, "Second").heading().checked(true),
        Item::new(4, "Thread B"),
    ])
    .unwrap();
    assert!(rows.has_headers());
    assert!(!rows.has_disclosures());
    assert_eq!(rows.disclosure_at(0), None);
    assert_eq!(rows.items()[2].checked, None);
    assert!(!rows.selectable(1));
    assert_eq!(rows.first_selectable(), Some(2));
    assert_eq!(rows.edge_row(false), Some(2));
    assert_eq!(rows.step_past_headers(1, false), 4);
    assert_eq!(rows.step_past_headers(3, true), 2);
    assert_eq!(rows.next_header(None, false), None);
    let mut search = rows.searchable(str::to_lowercase, |row| row.label.to_string());
    assert!(search.set_query("first"));
    assert!(search.rows().items().is_empty());
    assert!(search.set_query(""));
    let restored = search.rows().map_items(|row| {
        if row.heading {
            row.clone().disclosure(true)
        } else {
            row.clone()
        }
    });
    assert_eq!(restored.first_selectable(), Some(1));
    assert_eq!(restored.next_header(None, false), Some(1));
    assert!(restored.selectable(3));
}

#[test]
fn dynamic_type_limits_are_per_snapshot_and_leave_measured_rows_unscaled() {
    let rows = Rows::new([Item::new(1, "Group").heading(), Item::new(2, "Thread")])
        .unwrap()
        .with_variable_cells(
            73,
            |item| if item.is_header() { 44 } else { 73 },
            |_, _| crate::spacer(),
        );
    let larger = rows.clone().with_dynamic_type_limit(220);
    let scale = 2.183333333333333;
    assert!(!larger.same_snapshot(&rows));
    assert!(rows.same_snapshot(&larger.clone().with_dynamic_type_limit(180)));
    assert_eq!(rows.scaled_cell_height(73, scale), 132.);
    assert_eq!(larger.scaled_cell_height(73, scale), 160.);
    assert_eq!(larger.scaled_cell_height(73, 3.), 161.);
    assert_eq!(larger.scaled_cell_height(73, 0.8), 73.);
    assert_eq!(larger.scaled_cell_height(44, scale), 97.);
    assert_eq!(larger.cell_height_at(0), Some(44));
    assert_eq!(larger.cell_height_at(1), Some(73));
    assert_eq!(
        larger
            .with_dynamic_type_limit(0)
            .scaled_cell_height(73, scale),
        73.
    );
}

#[test]
fn list_search_keeps_the_snapshot_dynamic_type_limit() {
    let rows = Rows::new([Item::new(1, "One"), Item::new(2, "Two")])
        .unwrap()
        .with_variable_cells(50, |_| 58, |_, _| crate::spacer())
        .with_dynamic_type_limit(100);
    let mut search = rows.searchable(str::to_lowercase, |item| item.label.to_string());
    assert!(search.set_query("two"));
    for rows in [search.rows().clone(), search.rows().map_items(Clone::clone)] {
        let height = rows.cell_height_at(0).unwrap();
        assert_eq!(
            rows.scaled_cell_height(height, 2.),
            58.,
            "filtering changed the list's Dynamic Type limit"
        );
    }
}

#[test]
fn measured_rows_capture_snapshot_geometry_and_invalidate_after_remapping() {
    let calls = Arc::new(AtomicU16::new(0));
    let measured = calls.clone();
    let line = 19;
    let rows = Rows::new([Item::new(1, "First"), Item::new(2, "Next")])
        .unwrap()
        .with_variable_cells(
            30,
            move |item| {
                measured.fetch_add(1, Ordering::Relaxed);
                line * u16::try_from(item.label.lines().count()).unwrap()
            },
            |_, _| crate::spacer(),
        );
    let clone = rows.clone();
    assert_eq!(rows.cell_height_at(1), Some(19));
    assert_eq!(clone.cell_height_at(1), Some(19));
    let mut search = rows
        .clone()
        .searchable(str::to_lowercase, |item| item.label.to_string());
    assert!(search.set_query("next"));
    assert_eq!(search.rows().cell_height_at(0), Some(19));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let changed = rows.map_items(|item| Item::new(item.id, format!("{}\nMore", item.label)));
    let geometry = Heights::new((0..2).map(|i| u32::from(changed.cell_height_at(i).unwrap())));
    assert_eq!(geometry.top(2), 76);
    assert_eq!(geometry.at(38), 1);
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    let replacement = changed
        .clone()
        .with_variable_cells(30, |_| 51, |_, _| crate::spacer());
    assert!(!replacement.same_snapshot(&changed));
    assert_eq!(replacement.cell_height_at(1), Some(51));
    assert_eq!(changed.cell_height_at(1), Some(38));
}

#[test]
fn list_row_tab_stops_are_opt_in_and_leave_the_list_at_both_ends() {
    let plain = Rows::new([Item::new(4, "First"), Item::new(6, "Next")]).unwrap();
    assert_eq!(plain.next_tab_stop(Some(0), false), None);
    let rows = plain.clone().with_row_tab_stops();
    assert!(!plain.same_snapshot(&rows));
    assert_eq!(rows.next_tab_stop(None, false), Some(4));
    assert_eq!(rows.next_tab_stop(Some(0), false), Some(6));
    assert_eq!(rows.next_tab_stop(Some(1), true), Some(4));
    assert_eq!(rows.next_tab_stop(Some(0), true), None);
    assert_eq!(rows.next_tab_stop(Some(1), false), None);
    let headings = Rows::new([
        Item::new(1, "First").disclosure(true),
        Item::new(2, "Child"),
        Item::new(3, "Second").disclosure(false),
    ])
    .unwrap();
    assert_eq!(headings.next_tab_stop(Some(0), false), Some(3));
}

#[test]
fn template_label_commands_remain_separate_from_menus_and_follow_row_constraints() {
    let cmd = |key| RowCommand {
        key,
        label: "Record".into(),
    };
    let item = Item::new(42, "More")
        .context_menu([cmd("remove")])
        .cell_commands([cmd("primary"), cmd("second"), RowCommand::separator()])
        .disable_commands(["second"]);
    let rows = Rows::new([
        item,
        Item::new(17, "Header")
            .cell_commands([cmd("primary")])
            .heading(),
    ])
    .unwrap();
    let row = &rows.items()[0];
    assert!(row.allows_command("primary"));
    assert!(row.allows_command("remove"));
    assert!(!row.allows_command("second"));
    assert!(!row.allows_command(""));
    assert!(!row.allows_command("missing"));
    assert_eq!(row.commands.as_deref().unwrap(), [cmd("remove")]);
    assert!(!rows.items()[1].allows_command("primary"));
    let mut list = rows.searchable(str::to_lowercase, |r| r.label.to_string());
    assert!(list.set_query("more"));
    assert!(list.rows().items()[0].allows_command("primary"));
}

#[test]
fn list_dot_art_keeps_the_fallback_and_ignores_an_invalid_thumbnail() {
    let dot = super::MarkDot {
        x: 640,
        y: 640,
        radius: 128,
        stroke: 0,
        color: crate::Rgb(1, 2, 3),
    };
    let tile = super::RowMark::new("A".into(), crate::TextStyle::default(), 0)
        .with_dots(20, [dot].into())
        .with_thumbnail([1, 2].into());
    assert_eq!(tile.text, "A");
    let (size, dots) = tile.dots().unwrap();
    assert_eq!(size, 20);
    assert_eq!(&**dots, &[dot]);
    assert!(tile.thumbnail().is_none());
}
