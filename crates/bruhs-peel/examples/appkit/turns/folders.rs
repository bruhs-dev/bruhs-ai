use super::{control, save_window, schedule_driver, test_window};
use objc2_app_kit::{NSAccessibility, NSTableView, NSTextField};
use std::{path::PathBuf, time::Duration};

pub(super) fn run(directory: PathBuf, two_lines: bool) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let file = root.path().join("folders.json");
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
        threads.push(
            serde_json::json!({"id":id,"title":title,"project_name":project,
            "project_path":format!("/synthetic/{project}"),"model_id":"claude-sonnet-4-6",
            "updated_at_ms":10,"branch":branch,"messages":[]}),
        );
    }
    let saved = serde_json::json!({"threads":threads, "active_thread_id":"notes", "idle_settle_days":0,
        "labs_sidebar":{"enabled":true,"two_lines":two_lines},
        "known_thread_pulls":{"review":{"project":"/synthetic/Orchard","branch":"feature/shortcuts",
            "number":42,"state":"draft","handled":false}}});
    std::fs::write(&file, serde_json::to_vec(&saved)?)?;
    let app = bruhs_peel::open_snapshot(&file)?;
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
    assert_eq!(
        header.toolTip().expect("checkout path").to_string(),
        "/synthetic/Orchard"
    );
    if step == 0 {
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
                v.stringValue().to_string()
            })
            .collect();
        assert_eq!(fields.iter().any(|t| t == "#42"), two_lines, "{fields:?}");
        assert!(!fields.iter().any(|t| t == "Orchard"));
    } else if step == 2 {
        println!("AppKit folder disclosure toggled twice, two lines {two_lines}");
        std::process::exit(0);
    }
    assert!(header.accessibilityPerformPress());
    let next = dispatch2::DispatchTime::try_from(Duration::from_millis(100))
        .expect("next disclosure check");
    dispatch2::DispatchQueue::main()
        .after(next, move || inspect(directory, two_lines, step + 1))
        .expect("schedule disclosure check");
}
