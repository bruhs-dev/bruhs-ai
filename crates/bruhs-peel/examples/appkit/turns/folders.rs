use super::super::mac::find_control;
use super::{control, save_window, schedule_driver, test_window};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2_app_kit::{
    NSAccessibility, NSEvent, NSEventModifierFlags, NSEventType, NSTableView, NSTextField,
};
use objc2_foundation::NSPoint;
use std::{path::PathBuf, time::Duration};

pub(super) fn run(directory: PathBuf, two_lines: bool) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let projects = root.path().canonicalize()?;
    let file = root.path().join("folders.json");
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_millis();
    let mut threads = Vec::new();
    for (id, title, project, branch) in [
        ("release", "Release checklist", "Orchard", "release"),
        (
            "review",
            "Adjust keyboard shortcuts",
            "Orchard",
            "feature/shortcuts",
        ),
        ("notes", "Plan mobile testing", "Studio", "main"),
    ] {
        std::fs::create_dir_all(projects.join(project))?;
        threads.push(
            serde_json::json!({"id":id,"title":title,"project_name":project,
            "project_path":projects.join(project),"model_id":"claude-sonnet-4-6",
            "updated_at_ms":now - threads.len() as u128,"branch":branch,
            "role":(id == "review").then_some("writer"),"messages":[]}),
        );
    }
    let saved_icon =
        bruhs_models::base64::STANDARD.encode(include_bytes!("../../../assets/claude@3x.png"));
    let saved = serde_json::json!({"threads":threads, "active_thread_id":"release", "idle_settle_days":0,
        "roles":{"roles":[{"id":"writer","name":"Release readiness coordinator","instructions":"Write plainly."}]},
        "project_defaults":{
            (projects.join("Orchard").to_str().expect("UTF-8 project path")): {"artwork":{"emoji":"🍊"}},
            (projects.join("Studio").to_str().expect("UTF-8 project path")): {"artwork":{"png":{"data":saved_icon}}}
        },
        "labs_sidebar":{"enabled":true,"two_lines":two_lines},
        "known_thread_pulls":{"review":{"project":projects.join("Orchard"),"branch":"feature/shortcuts",
            "number":12345,"state":"draft","handled":false}}});
    std::fs::write(&file, serde_json::to_vec(&saved)?)?;
    let app = desktop_with_files(
        Some(&data),
        None,
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_live_store(file),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || inspect(directory, two_lines, 0));
    peel::run("Peel checks", 1280, 900, app)
}

fn inspect(directory: PathBuf, two_lines: bool, step: u8) {
    let window = test_window();
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("sidebar");
    let count = table.numberOfRows();
    let header = table
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("folder");
    assert_eq!(count, if step == 1 { 3 } else { 5 });
    assert_eq!(header.isAccessibilityExpanded(), step != 1);
    assert_eq!(
        header
            .accessibilityLabel()
            .expect("folder label")
            .to_string(),
        "Orchard, 2 threads"
    );
    assert!(header
        .toolTip()
        .expect("checkout path")
        .to_string()
        .ends_with("/Orchard"));
    for (index, size) in [(0, 14.), (if step == 1 { 1 } else { 3 }, 42.)] {
        let row = table
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("folder");
        assert!(
            row.subviews().to_vec().iter().any(|view| {
                let Some(icon) = view.downcast_ref::<objc2_app_kit::NSImageView>() else {
                    return false;
                };
                !icon.isHidden()
                    && !icon.isAccessibilityElement()
                    && icon.contentTintColor().is_none()
                    && icon.image().is_some_and(|image| image.size().width == size)
            }),
            "folder artwork missing at row {index}"
        );
    }
    if step == 0 {
        assert!(find_control(&window, "notice").is_none());
        let name = if two_lines {
            "folders-review.png"
        } else {
            "folders-compact.png"
        };
        save_window(&window, &directory.join(name));
        assert_eq!(
            table.rectOfRow(1).size.height,
            if two_lines { 64. } else { 44. },
            "folder cards reserve a redundant project line"
        );
        let card = table
            .viewAtColumn_row_makeIfNecessary(0, 2, true)
            .expect("review");
        let fields: Vec<_> = card
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|v| v.downcast::<NSTextField>().ok())
            .filter(|v| !v.isHidden())
            .map(|v| {
                let rect = v.frame();
                assert!(
                    rect.origin.y >= 0.
                        && rect.origin.y + rect.size.height <= card.bounds().size.height,
                    "text outside card: {:?}",
                    v.stringValue()
                );
                if v.stringValue().to_string() == "#12345" {
                    assert!(v.isAccessibilityElement());
                    assert!(
                        v.cell().expect("number measurement").cellSize().width <= rect.size.width
                    );
                }
                v.stringValue().to_string()
            })
            .collect();
        assert_eq!(
            fields.iter().any(|t| t == "#12345"),
            two_lines,
            "review number needs its own unclipped field: {fields:?}"
        );
        assert_eq!(
            fields.iter().any(|t| t == "Release readiness coordinator"),
            two_lines,
            "{fields:?}"
        );
        assert!(!fields.iter().any(|t| t == "Orchard"));
    } else if step == 2 {
        assert!(window.makeFirstResponder(Some(&table)));
        move_to(&table, 1);
        move_to(&table, 2);
        assert!(find_control(&window, "peel-row-tooltip").is_none());
    } else if step == 3 {
        let tip = find_control(&window, "peel-row-tooltip")
            .expect("hover must reveal the full thread identity");
        let text = tip.accessibilityLabel().expect("tooltip text").to_string();
        for part in [
            "Adjust keyboard shortcuts",
            "Orchard",
            "This computer",
            "feature/shortcuts",
            "Claude Sonnet 4.6",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!text.contains("Release checklist"));
        assert!(window.firstResponder().as_deref() == Some(&*table));
        let anchor = table.convertRect_toView(table.rectOfRow(2), window.contentView().as_deref());
        let top = anchor.origin.y + anchor.size.height;
        assert!((top - tip.frame().origin.y - tip.frame().size.height).abs() <= 1.);
        assert_eq!(tip.frame().size.width, 284.);
        assert!(tip.frame().origin.x >= table.bounds().size.width);
        save_window(&window, &directory.join("folder-hover.png"));
        move_to(&table, 0);
        assert!(find_control(&window, "peel-row-tooltip").is_none());
        println!("AppKit folder disclosure toggled twice, two lines {two_lines}");
        std::process::exit(0);
    }
    if step < 2 {
        assert!(header.accessibilityPerformPress());
    }
    let next =
        dispatch2::DispatchTime::try_from(Duration::from_millis(if step == 2 { 650 } else { 100 }))
            .expect("next disclosure check");
    dispatch2::DispatchQueue::main()
        .after(next, move || inspect(directory, two_lines, step + 1))
        .expect("schedule disclosure check");
}

fn move_to(table: &NSTableView, row: isize) {
    let rect = table.rectOfRow(row);
    let point = table.convertPoint_toView(
        NSPoint::new(24., rect.origin.y + rect.size.height / 2.),
        None,
    );
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved,point,NSEventModifierFlags::empty(),0.,table.window().expect("list window").windowNumber(),None,0,0,0.,
    ).expect("row pointer");
    table.mouseMoved(&event);
}
