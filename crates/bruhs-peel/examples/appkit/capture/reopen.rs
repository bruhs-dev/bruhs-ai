use super::*;

pub(super) fn seed(path: &Path) -> std::io::Result<()> {
    let capture = |kind, title: &str| {
        let mut c = bruhs_models::CaptureRecord::new(kind, &format!("{title}\nOriginal notes."), 1)
            .expect("saved fixture");
        c.id = title.into();
        c
    };
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"threads":[],"captures":[
            capture(bruhs_models::CaptureKind::MessageDraft,"Honeysuckle"),capture(bruhs_models::CaptureKind::Note,"Watercress")
        ]}))?,
    )?;
    Ok(())
}

pub(super) fn advance(directory: &Path, workspace: &Path, index: usize) -> Option<usize> {
    use super::super::{
        local_inbox::{type_field, write},
        mac::{enter, send_key},
    };
    use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags};
    let window = test_window();
    let w = &*window;
    let snap = |name| {
        save_view(
            &w.contentView().expect("capture workspace"),
            &directory.join(format!("{name}.png")),
        )
    };
    let step = index - DESTINATIONS.len();
    let note = step >= 3;
    let (query, results, needle, saved) = if note {
        (
            "search-query",
            "search-results",
            "Watercress",
            "Watercress\nMark the creek bed.",
        )
    } else {
        (
            "command-query",
            "command-results",
            "Honeysuckle",
            "Honeysuckle\nWait for spring.",
        )
    };
    match step {
        0 => {
            assert!(shortcut(w, "k", 40, false));
            type_field(w, query, needle);
        }
        1 | 4 => {
            if find_control(w, results).is_none() {
                return Some(index);
            }
            enter(w);
            let editor = control(w, "capture-text")
                .downcast::<NSTextView>()
                .expect("editable record");
            assert!(w.firstResponder().as_deref() == Some(&*editor));
            assert!(editor.string().to_string().starts_with(needle));
            let kind = control(w, "capture-task")
                .downcast::<NSButton>()
                .expect("locked kind");
            assert!(!kind.isEnabled());
            assert_eq!(
                NSAccessibility::accessibilityLabel(
                    &*control(w, "capture-save")
                        .downcast::<NSButton>()
                        .expect("save")
                )
                .expect("save name")
                .to_string(),
                "Save capture"
            );
            write(&editor, saved);
            snap(if note { "edit-note" } else { "edit-message" });
            let save = control(w, "capture-save");
            assert!(w.makeFirstResponder(Some(&save)));
            send_key(w, " ", 49, NSEventModifierFlags::empty());
        }
        2 | 5 => {
            if find_control(w, "capture-saving").is_some() {
                return Some(index);
            }
            assert!(find_control(w, "capture-error").is_none());
            let disk: serde_json::Value =
                serde_json::from_slice(&fs::read(workspace).expect("desktop")).expect("fixture");
            let rows = disk["captures"].as_array().expect("captures");
            assert_eq!(rows.len(), DESTINATIONS.len() + 2);
            let record = rows
                .iter()
                .find(|c| c["id"] == needle)
                .expect("same capture");
            assert!(record["target_id"].is_null());
            assert_eq!(record["body"], saved.split_once('\n').expect("body").1);
            for key in ["inbox_conversations", "knowledge_documents"] {
                assert_eq!(disk[key].as_array().expect("linked records").len(), 1);
            }
            if note {
                if find_control(w, results).is_none() {
                    return Some(index);
                }
                snap("search-after-edit");
                return None;
            }
            let chat = draft(w);
            assert_eq!(chat.string().to_string(), CHAT);
            assert!(w.firstResponder().as_deref() == Some(&*chat));
            assert!(shortcut(w, "f", 3, true));
        }
        3 => type_field(w, query, needle),
        _ => unreachable!(),
    }
    Some(index + 1)
}
