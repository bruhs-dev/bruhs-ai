use super::mac::{control, press, save_window, schedule_driver, shortcut, test_window};
use bruhs_models::{
    agent::AgentProvider,
    delivery::writer_catalog::WriterCatalog,
    runtime_models::{ModelChoice, RuntimeModels},
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, RuntimeModelHost};
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSButton, NSTableView, NSTextField, NSView};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
};

struct Runtimes;

fn choice(id: &str, label: &str, provider: AgentProvider) -> ModelChoice {
    ModelChoice {
        id: id.into(),
        label: label.into(),
        provider,
    }
}

impl RuntimeModelHost for Runtimes {
    fn disabled(&self, _: &Path) -> io::Result<HashSet<AgentProvider>> {
        Ok(HashSet::new())
    }

    fn list(&self, provider: AgentProvider, _: &Path) -> RuntimeModels {
        let models = match provider {
            AgentProvider::Cursor => [("low", "Low"), ("medium", "Medium"), ("high", "High")]
                .map(|(id, name)| {
                    choice(
                        &format!("cursor/gpt-5.5-{id}"),
                        &format!("GPT-5.5 {name}"),
                        provider,
                    )
                })
                .into_iter()
                .chain([choice("cursor/composer-2", "Composer 2", provider)])
                .collect(),
            AgentProvider::Acp => vec![choice("acp/kiro/auto", "Kiro: auto", provider)],
            _ => Vec::new(),
        };
        RuntimeModels {
            models,
            error: None,
        }
    }

    fn accents(&self) -> HashMap<String, u32> {
        HashMap::from([("kiro".to_owned(), 0x4f_9d_69)])
    }
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule picker step");
}

fn open(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| open(step, directory));
    }
    press(&test_window(), "model");
    after(0, move |step| check(step, directory));
}

fn effort(models: &NSTableView, name: &str) -> Retained<NSButton> {
    for row in 0..models.numberOfRows() {
        let cell = models
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("model cell");
        for view in cell.subviews().to_vec() {
            let Ok(button) = view.downcast::<NSButton>() else {
                continue;
            };
            if !button.isHidden()
                && NSAccessibility::accessibilityLabel(&*button)
                    .is_some_and(|label| label.to_string() == name)
            {
                assert!(button.isEnabled());
                let target = button.cell().expect("effort button cell");
                assert!(target.isAccessibilityElement());
                assert_eq!(
                    target
                        .accessibilityLabel()
                        .expect("effort name")
                        .to_string(),
                    name
                );
                let frame = button.frame();
                assert!(
                    frame.origin.x >= 0.
                        && frame.origin.x + frame.size.width <= cell.bounds().size.width
                );
                return button;
            }
        }
    }
    panic!("missing effort button {name}")
}

fn check_numbers(models: &NSTableView, selected: &str) {
    fn find(view: &NSView, name: &str) -> bool {
        for child in view.subviews().to_vec() {
            if let Some(field) = child.downcast_ref::<NSTextField>() {
                if field.stringValue().to_string() == name {
                    let width = field.visibleRect().size.width;
                    let needed = field.intrinsicContentSize().width;
                    assert!(
                        width >= needed && needed > 0.,
                        "{name} needs {needed}, has {width}"
                    );
                    return true;
                }
            } else if find(&child, name) {
                return true;
            }
        }
        false
    }
    for (row, name) in (0..).zip(["⌘1", selected, "⌘5"]) {
        let cell = models
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("model row");
        assert!(find(&cell, name), "missing {name}");
    }
}

fn selected(step: usize, directory: PathBuf) {
    if step < 8 {
        return after(step, move |step| selected(step, directory));
    }
    let window = test_window();
    let models = control(&window, "models")
        .downcast::<NSTableView>()
        .expect("model rows");
    assert_eq!(
        effort(&models, "✓ High GPT-5.5").title().to_string(),
        "✓ High"
    );
    let options = control(&window, "model-options")
        .downcast::<NSTableView>()
        .expect("model options");
    assert!(options.selectedRow() >= 0);
    save_window(&window, &directory.join("picker-high.png"));
    check_numbers(&models, "⌘4");
    let option = options
        .viewAtColumn_row_makeIfNecessary(0, options.selectedRow(), true)
        .expect("selected effort");
    let labels: Vec<_> = option
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<NSTextField>().ok())
        .filter(|label| !label.isHidden() && label.isAccessibilityElement())
        .map(|label| label.stringValue().to_string())
        .collect();
    for name in ["High", "Effort", "✓"] {
        assert!(labels.iter().any(|label| label == name), "{labels:?}");
    }
    println!("AppKit accessibility press selected High in the model and options lists");
    assert!(shortcut(&window, "3", 20, false));
    after(0, move |step| numbered(step, directory));
}

fn numbered(step: usize, directory: PathBuf) {
    if step < 8 {
        return after(step, move |step| numbered(step, directory));
    }
    let window = test_window();
    let models = control(&window, "models")
        .downcast::<NSTableView>()
        .expect("model rows");
    if step == 8 {
        assert_eq!(
            effort(&models, "✓ Medium GPT-5.5").title().to_string(),
            "✓ Medium"
        );
        save_window(&window, &directory.join("picker-command-3.png"));
        assert!(shortcut(&window, "5", 23, false));
        return after(step, move |step| numbered(step, directory));
    }
    if step < 16 {
        return after(step, move |step| numbered(step, directory));
    }
    assert_eq!(models.selectedRow(), 2);
    save_window(&window, &directory.join("picker-command-5.png"));
    println!("AppKit Command–3 chose Medium and Command–5 selected Composer 2");
    window.setContentSize(objc2_foundation::NSSize::new(1080., 770.));
    after(0, move |step| resized(step, directory));
}

fn resized(step: usize, directory: PathBuf) {
    if step < 12 {
        return after(step, move |step| resized(step, directory));
    }
    let window = test_window();
    let query = control(&window, "model-query");
    let frame = query.convertRect_toView(query.bounds(), None);
    let shell = window.contentView().expect("window content");
    let title = shell.bounds().size.height - frame.origin.y - frame.size.height;
    assert!(title >= 48., "Search behind the window controls");
    save_window(&window, &directory.join("picker-resized.png"));
    press(&window, "close-model");
    after(0, move |step| dismissed(step, directory));
}

fn dismissed(step: usize, directory: PathBuf) {
    if step < 8 {
        return after(step, move |step| dismissed(step, directory));
    }
    let window = test_window();
    let draft = super::mac::draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*draft));
    save_window(&window, &directory.join("picker-dismissed.png"));
    println!("AppKit picker resized above the composer and returned focus to the draft");
    std::process::exit(0);
}

fn check(step: usize, directory: PathBuf) {
    if step < 60 {
        return after(step, move |step| check(step, directory));
    }
    let window = test_window();
    let rail = control(&window, "model-providers")
        .downcast::<NSTableView>()
        .expect("provider rail");
    assert_eq!(rail.rowHeight(), 38.);
    let mut tips = Vec::new();
    for row in 0..rail.numberOfRows() {
        let cell: objc2::rc::Retained<NSView> = rail
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("rail cell");
        tips.push(cell.toolTip().map(|t| t.to_string()).unwrap_or_default());
    }
    assert!(tips.iter().any(|t| t == "Cursor"), "{tips:?}");
    assert!(tips.iter().any(|t| t == "Kiro"), "{tips:?}");
    let models = control(&window, "models")
        .downcast::<NSTableView>()
        .expect("model rows");
    assert_eq!(models.rowHeight(), 34.);
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("picker-cursor.png"));
    check_numbers(&models, "⌘3");
    println!("AppKit provider rail tooltips {tips:?}, model chips and accents captured");
    assert_eq!(
        effort(&models, "✓ Medium GPT-5.5").title().to_string(),
        "✓ Medium"
    );
    let _ = effort(&models, "High GPT-5.5")
        .cell()
        .expect("High effort cell")
        .accessibilityPerformPress();
    after(0, move |step| selected(step, directory));
}

/// Open the model picker on a Cursor thread beside a coloured Kiro
/// instance and capture the provider rail and model rows in `directory`.
pub fn run(directory: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let model = desktop_with_files(
        None,
        Some(&project),
        "cursor/gpt-5.5-medium".into(),
        |_| Ok(WriterCatalog::saved_model_metadata()),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_runtime_models(Runtimes),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || open(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
