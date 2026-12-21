use super::mac::{control, draft, press_text, save_window, schedule_driver, test_window};
use bruhs_models::logic::rich_response::{widget_state_key, WidgetState};
use bruhs_peel::chat::{
    desktop_with_files, DesktopServices, ExportWidget, FileStore, WidgetSource,
};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSSize, NSString};
use objc2_web_kit::WKWebView;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

const HTML: &str = r#"<label>Count <input id="count" type="number"></label>
<script>
bruhs.ready.then(async saved => {
    try { window.top.location.href = 'about:blank#widget-probe'; } catch {}
    const image = new Image();
    image.src = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="green"/></svg>');
    await image.decode();
    document.body.prepend(image);
    const field = document.getElementById('count');
    if (saved == null) {
        bruhs.setState({reset: field.value === ''});
    } else if (saved.count === 7) {
        bruhs.setState({restored: field.value});
    } else {
        const count = saved.count + 1;
        field.value = count;
        bruhs.setState({count});
        field.value = 74;
    }
});
</script>
"#;

const CHECK_SHELL: &str = r#"{
    const frames = document.querySelectorAll('iframe');
    if (frames.length === 1 && frames[0].getAttribute('sandbox') === 'allow-scripts'
        && frames[0].srcdoc && typeof window.bruhsHostInit === 'function'
        && location.hash !== '#widget-probe') {
        document.title = 'Counter sandbox verified';
    }
}"#;

static SAVED: OnceLock<String> = OnceLock::new();

static RELOADED: AtomicBool = AtomicBool::new(false);
static RESET: AtomicBool = AtomicBool::new(false);

struct Host;

impl bruhs_peel::WidgetHost for Host {
    fn load(&self, widget: &ExportWidget) -> Result<(String, WidgetState), String> {
        let WidgetSource::Html(html) = &widget.source else {
            panic!("expected the inline counter");
        };
        let state = WidgetState {
            custom: json!({"count": 6}),
            ..WidgetState::default()
        };
        Ok((html.clone(), state))
    }

    fn save(&self, key: &str, state: &WidgetState) -> Result<(), String> {
        if state.custom == json!({"restored": "74"}) {
            RELOADED.store(true, Ordering::Release);
        } else if state.custom == json!({"reset": true}) {
            RESET.store(true, Ordering::Release);
        }
        if state.custom == json!({"count": 7})
            && state
                .fields
                .get("id:count")
                .is_some_and(|field| field.value == "7")
        {
            SAVED.get_or_init(|| key.to_owned());
        }
        Ok(())
    }
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule widget step");
}

fn mounted(window: &NSWindow) -> Option<Retained<WKWebView>> {
    assert_eq!(
        draft(window).string().length(),
        0,
        "widget changed the draft"
    );
    viewer(window)
}

fn viewer(window: &NSWindow) -> Option<Retained<WKWebView>> {
    let mut views = control(window, "reply")
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<WKWebView>().ok());
    let first = views.next();
    assert!(views.next().is_none(), "multiple widget views");
    first
}

fn open(step: usize, directory: PathBuf) {
    let window = test_window();
    assert!(mounted(&window).is_none(), "widget opened without a press");
    if step < 20 {
        return after(step, move |step| open(step, directory));
    }
    assert!(SAVED.get().is_none());
    press_text(&window, "reply", "Open widget · Counter");
    after(0, move |step| ready(step, directory));
}

fn ready(step: usize, directory: PathBuf) {
    let window = test_window();
    let Some(widget) = mounted(&window) else {
        assert!(step < 420, "Counter never mounted");
        return after(step, move |step| ready(step, directory));
    };
    let Some(key) = SAVED.get() else {
        assert!(step < 420, "Counter never saved the incremented value");
        return after(step, move |step| ready(step, directory));
    };
    assert_eq!(key, &widget_state_key("widgets/42/1/0", HTML));
    // SAFETY: The test reads the widget on the main thread that owns it.
    let (loading, title) = unsafe { (widget.isLoading(), widget.title()) };
    if loading || title.is_none_or(|title| title.to_string() != "Counter sandbox verified") {
        assert!(
            step < 420,
            "expected one sandboxed srcdoc in the trusted shell"
        );
        if !loading && step.is_multiple_of(5) {
            let script = NSString::from_str(CHECK_SHELL);
            // SAFETY: The synthetic shell is inspected on the main thread without a completion.
            unsafe { widget.evaluateJavaScript_completionHandler(&script, None) };
        }
        return after(step, move |step| ready(step, directory));
    }
    let original = (
        Retained::as_ptr(&widget) as usize,
        widget.frame().size.width,
    );
    window.setContentSize(NSSize::new(920., 720.));
    after(0, move |step| resized(step, original, directory));
}

fn resized(step: usize, original: (usize, f64), directory: PathBuf) {
    let window = test_window();
    let widget = mounted(&window).expect("widget stayed mounted through resize");
    assert_eq!(Retained::as_ptr(&widget) as usize, original.0);
    if step < 10 || widget.frame().size.width >= original.1 {
        assert!(step < 120, "widget did not shrink");
        return after(step, move |step| resized(step, original, directory));
    }
    assert!(widget.frame().size.width > 100.);
    // SAFETY: The widget belongs to this test window on the main thread.
    let title = unsafe { widget.title() }.expect("widget shell title after resize");
    assert_eq!(title.to_string(), "Counter sandbox verified");
    widget.scrollRectToVisible(widget.bounds());
    assert!(widget.visibleRect().size.height > 0.);
    for key in ["previous", "next"] {
        assert!(
            super::mac::find_control(&window, key).is_none(),
            "desktop header showed fallback thread navigation: {key}"
        );
    }
    for key in ["details-toggle", "terminal-toggle", "panel-toggle"] {
        let button = control(&window, key);
        assert!(button.visibleRect().size.width > 0., "hidden {key}");
        super::composer::check_button_hover(&window, key);
    }
    save_window(&window, &directory.join("inline-widget.png"));
    let name = objc2_app_kit::NSAccessibility::accessibilityLabel(&*widget).expect("widget label");
    assert_eq!(
        name.to_string(),
        "Counter",
        "the web view needs its own title"
    );
    press_text(&window, "reply", "Show source · Counter");
    after(0, move |step| source(step, original.0, true));
}

fn source(step: usize, retained: usize, visible: bool) {
    if step < 10 {
        return after(step, move |step| source(step, retained, visible));
    }
    let window = test_window();
    let widget = mounted(&window).expect("widget retained when inspecting source");
    assert_eq!(Retained::as_ptr(&widget) as usize, retained);
    if visible {
        press_text(&window, "reply", "Hide source · Counter");
        return after(0, move |step| source(step, retained, false));
    }
    let height = widget.frame().size.height;
    press_text(&window, "reply", "Expand · Counter");
    after(0, move |step| expansion(step, retained, height, true));
}

fn expansion(step: usize, retained: usize, height: f64, expanded: bool) {
    if step < 12 {
        return after(step, move |step| {
            expansion(step, retained, height, expanded)
        });
    }
    let window = test_window();
    let widget = viewer(&window).expect("retained widget");
    assert_eq!(
        Retained::as_ptr(&widget) as usize,
        retained,
        "expanding must keep the live sandbox"
    );
    if expanded {
        assert!(
            widget.frame().size.height > height,
            "widget height was {height} and became {}",
            widget.frame().size.height
        );
        super::mac::press(&window, "widget-collapse");
        return after(0, move |step| expansion(step, retained, height, false));
    }
    assert_eq!(widget.frame().size.height, height);
    assert!(mounted(&window).is_some());
    if std::env::args().any(|arg| arg == "--widgets-fullscreen") {
        press_text(&window, "reply", "Fullscreen · Counter");
        return after(0, move |step| full_screen(step, retained, 0));
    }
    press_text(&window, "reply", "Reload · Counter");
    after(0, move |step| check_values(step, false));
}

fn check_values(step: usize, reset: bool) {
    let window = test_window();
    let flag = if reset { &RESET } else { &RELOADED };
    if !flag.load(Ordering::Acquire) || mounted(&window).is_none() {
        assert!(
            step < 360,
            "Counter lost the final edit on reload or its reset failed (reset={reset})"
        );
        return after(step, move |step| check_values(step, reset));
    }
    if !reset {
        press_text(&window, "reply", "Reset saved values · Counter");
        return after(0, move |step| check_values(step, true));
    }
    println!("AppKit reloaded the last field edit and then cleared saved and live widget values");
    press_text(&window, "reply", "Close widget · Counter");
    after(0, closed);
}

fn full_screen(step: usize, retained: usize, stage: u8) {
    use objc2_app_kit::NSWindowStyleMask;
    let window = test_window();
    let full = window.styleMask().contains(NSWindowStyleMask::FullScreen);
    let expected = matches!(stage, 0 | 2 | 3 | 4);
    if step < 65 || full != expected {
        assert!(step < 300, "fullscreen transition {stage} did not settle");
        return after(step, move |step| full_screen(step, retained, stage));
    }
    let widget = viewer(&window).expect("live fullscreen widget");
    assert_eq!(Retained::as_ptr(&widget) as usize, retained);
    match stage {
        0 | 3 => super::mac::press(&window, "widget-collapse"),
        1 | 4 => window.toggleFullScreen(None),
        2 => press_text(&window, "reply", "Fullscreen · Counter"),
        _ => {
            println!("AppKit restored both widget fullscreen entry modes");
            press_text(&window, "reply", "Close widget · Counter");
            return after(0, closed);
        }
    }
    after(0, move |step| full_screen(step, retained, stage + 1));
}

fn closed(step: usize) {
    if mounted(&test_window()).is_some() {
        assert!(step < 90, "widget stayed mounted after close");
        return after(step, closed);
    }
    println!("AppKit sandboxed Counter saved its state, resized and closed");
    std::process::exit(0);
}

/// Exercise a synthetic inline chat widget and capture its resized window.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&directory)?;
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let store = root.path().join("desktop-state.json");
    let state = json!({
        "active_thread_id": "widgets",
        "threads": [{
            "id": "widgets", "title": "Counter", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "updated_at_ms": bruhs_models::EpochMs::now().as_millis(),
            "messages": [
                {"role": "user", "content": "Show a counter."},
                {"role": "assistant", "started_at_ms": 42, "content": format!("```bruhs-html Counter\n{HTML}```")}
            ]
        }]
    });
    std::fs::write(&store, serde_json::to_vec(&state)?)?;
    let files = FileStore::new(|_, _| Err("no uploads"), |_| false);
    let services = DesktopServices::from(files)
        .with_live_store(store)
        .with_widgets(Host);
    let model = desktop_with_files(
        Some(&data),
        Some(&project),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        super::chat::with_tools(services),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || open(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
