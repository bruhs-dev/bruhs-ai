use super::mac::{
    control, find_control, save_window, schedule_driver, send_key, shortcut, test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2_app_kit::{NSEventModifierFlags, NSTextField, NSWindow};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "media/players.rs"]
mod players;

static EXTERNAL: AtomicUsize = AtomicUsize::new(0);
static CAPTION_READS: AtomicUsize = AtomicUsize::new(0);

const REPLY: &str = r#"Here is the chart.

![Build chart](chart.png)

Run cargo build, then cargo test.

![Remote chart](https://example.invalid/remote.png)

[Voice memo](
  memo.wav
)

```bruhs-media
{"kind":"video","src":"mint.mp4","title":"Mint","poster":"chart.png",
 "tracks":[{"kind":"captions","src":"https://example.invalid/voice.vtt","language":"en","label":"English"}]}
```

[Sample](red.pdf)

~~~bruhs-media
{"kind":"video","src":"ftp://example.invalid/movie.mp4"}
~~~"#;

struct Host;

impl bruhs_peel::MediaHost for Host {
    fn image(&self, src: &str, _: Option<&str>) -> Result<Vec<u8>, String> {
        assert_eq!(src, "chart.png");
        Ok(include_bytes!("../../assets/camera@3x.png").to_vec())
    }

    fn media(
        &self,
        src: &str,
        _: Option<&str>,
        kind: bruhs_models::logic::rich_response::MediaKind,
    ) -> Result<Vec<u8>, String> {
        if src == "red.pdf" {
            assert_eq!(kind, bruhs_models::logic::rich_response::MediaKind::Pdf);
            return Ok(players::red_pdf());
        }
        if src == "mint.mp4" {
            assert_eq!(kind, bruhs_models::logic::rich_response::MediaKind::Video);
            return Ok(include_bytes!("media/mint.mp4").to_vec());
        }
        assert_eq!(src, "memo.wav");
        assert_eq!(kind, bruhs_models::logic::rich_response::MediaKind::Audio);
        Ok(players::silence())
    }

    fn external_image(&self, src: &str) -> Result<Vec<u8>, String> {
        assert_eq!(src, "https://example.invalid/remote.png");
        EXTERNAL.fetch_add(1, Ordering::SeqCst);
        Ok(include_bytes!("../../assets/camera@3x.png").to_vec())
    }

    fn captions(&self, src: &str, _: Option<&str>) -> Result<Vec<u8>, String> {
        CAPTION_READS.fetch_add(1, Ordering::SeqCst);
        assert_eq!(src, "https://example.invalid/voice.vtt");
        Ok(b"WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nFresh mint\n\n".to_vec())
    }
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule media step");
}

fn label(window: &NSWindow, key: &str) -> String {
    control(window, key)
        .downcast::<NSTextField>()
        .map(|field| field.stringValue().to_string())
        .unwrap_or_default()
}

fn image(step: usize, directory: PathBuf) {
    if step < 60 {
        return after(step, move |step| image(step, directory));
    }
    let window = test_window();
    assert_eq!(EXTERNAL.load(Ordering::SeqCst), 0);
    super::mac::press_text(&window, "reply", "Zoom · Build chart");
    after(0, move |step| zoom(step, directory, true));
}

fn zoom(step: usize, directory: PathBuf, enlarged: bool) {
    use objc2_app_kit::{NSAccessibility, NSImageView, NSScrollView};
    use objc2_foundation::NSPoint;
    let window = test_window();
    let mut views = control(&window, "reply")
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<NSScrollView>().ok())
        .filter(|scroll| scroll.allowsMagnification());
    let scroll = views.next();
    assert!(views.next().is_none());
    if scroll.is_some() != enlarged {
        assert!(step < 150, "image did not switch between Zoom and Fit");
        return after(step, move |step| zoom(step, directory, enlarged));
    }
    assert_eq!(EXTERNAL.load(Ordering::SeqCst), 0);
    if let Some(scroll) = scroll {
        assert_eq!(scroll.magnification(), 2.);
        assert_eq!(
            scroll
                .accessibilityLabel()
                .expect("zoomed image label")
                .to_string(),
            "Build chart"
        );
        let page = scroll
            .documentView()
            .expect("zoomed image content")
            .downcast::<NSImageView>()
            .expect("native image");
        assert!(page.image().is_some());
        let mut region = scroll.frame();
        region.origin.y -= 64.;
        region.size.height += 64.;
        control(&window, "reply").scrollRectToVisible(region);
        if step < 18 {
            return after(step, move |step| zoom(step, directory, enlarged));
        }
        save_window(&window, &directory.join("zoomed-image.png"));
        scroll.setMagnification(3.);
        page.scrollPoint(NSPoint::new(30., 20.));
        let origin = scroll.documentVisibleRect().origin;
        assert!(origin.x > 0. && origin.y > 0., "zoomed image cannot pan");
        super::mac::press_text(&window, "reply", "Fit · Build chart");
        return after(0, move |step| zoom(step, directory, false));
    }
    super::mac::press_text(&window, "reply", "Source · Remote chart");
    after(0, move |step| consent(step, 0, directory));
}

fn consent(step: usize, stage: u8, directory: PathBuf) {
    use super::mac::press_text;
    use objc2_app_kit::NSTextView;
    let window = test_window();
    let text = control(&window, "reply")
        .downcast::<NSTextView>()
        .expect("transcript")
        .string()
        .to_string();
    assert!(text.contains("Media must use a project file"));
    assert!(text.contains("ftp://example.invalid/movie.mp4"));
    let approvals = text.matches("Load external media").count();
    let ready = match stage {
        0 => text.contains("Preview\nhttps://example.invalid/remote.png") && approvals == 1,
        1 => approvals == 2,
        _ => text.matches("Download").count() == 2 && approvals == 1,
    };
    if !ready {
        assert!(step < 180, "unexpected media stage {stage}: {text}");
        return after(step, move |step| consent(step, stage, directory));
    }
    if stage < 2 {
        assert_eq!(EXTERNAL.load(Ordering::SeqCst), 0);
        press_text(
            &window,
            "reply",
            if stage == 0 {
                "Preview · Remote chart"
            } else {
                "Load external media · Remote chart"
            },
        );
        return after(0, move |step| consent(step, stage + 1, directory));
    }
    assert_eq!(EXTERNAL.load(Ordering::SeqCst), 1);
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("inline-image.png"));
    assert!(find_control(&window, "thread-find").is_none());
    assert!(shortcut(&window, "f", 3, false), "Cmd+F opens find");
    after(0, move |step| typed(step, directory));
}

fn typed(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| typed(step, directory));
    }
    let window = test_window();
    control(&window, "thread-find");
    send_key(&window, "cargo", 8, NSEventModifierFlags::empty());
    after(0, move |step| found(step, directory));
}

fn found(step: usize, directory: PathBuf) {
    if step < 20 {
        return after(step, move |step| found(step, directory));
    }
    let window = test_window();
    assert_eq!(label(&window, "thread-find-count"), "1 of 3");
    save_window(&window, &directory.join("find-bar.png"));
    players::open(directory);
}

fn attachment(step: usize, stage: u8) {
    use super::mac::{draft, press, press_text};
    use objc2_app_kit::NSTextView;
    let window = test_window();
    let key = ["reply", "panel-content", "panel-image", "draft"][usize::from(stage)];
    let Some(view) = find_control(&window, key) else {
        assert!(step < 180, "missing {key}");
        return after(step, move |step| attachment(step, stage));
    };
    match stage {
        0 => {
            let text = view
                .downcast::<NSTextView>()
                .expect("transcript")
                .string()
                .to_string();
            assert!(text.contains("sent.txt") && text.contains("question.png"));
            assert!(
                !text.contains("/fixture/"),
                "private storage paths in transcript"
            );
            press_text(&window, "reply", "Open sent.txt");
        }
        1 => {
            assert_eq!(label(&window, "panel-path"), "sent.txt");
            let text = view.downcast::<NSTextView>().expect("source preview");
            assert_eq!(text.string().to_string(), "This is the sent file. 🍊");
            press_text(&window, "reply", "Open question.png");
        }
        2 => {
            assert_eq!(label(&window, "panel-path"), "question.png");
            assert!(find_control(&window, "panel-content").is_none());
            assert!(view.visibleRect().size.height > 0.);
            press(&window, "panel-close");
        }
        _ => {
            assert!(find_control(&window, "panel-image").is_none());
            assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
            println!("AppKit sent and question file previews passed");
            std::process::exit(0);
        }
    }
    after(0, move |step| attachment(step, stage + 1));
}

/// Exercise sent and question files, or capture a project image and thread search.
pub fn run(directory: PathBuf, attachments: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(&directory)?;
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let store = root.path().join("desktop-state.json");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let mut state = serde_json::json!({
        "active_thread_id": "media",
        "threads": [{
            "id": "media", "title": "Build chart", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "updated_at_ms": now, "messages": [
                {"role": "user", "content": "Chart the cargo build times."},
                {"role": "assistant", "content": REPLY}
            ]
        }]
    });
    let mut services = DesktopServices::from(FileStore::new(
        |_, _| Err("no uploads"),
        |path| matches!(path, "/fixture/sent.txt" | "/fixture/question.png"),
    ));
    if attachments {
        state["threads"][0]["messages"] = serde_json::json!([
            {"role":"user","content":"Check this file.", "files":[{"name":"sent.txt","path":"/fixture/sent.txt"}]},
            {"role":"assistant","content":"Here is the image.", "files":[{"name":"question.png","path":"/fixture/question.png"}]}
        ]);
        services = super::chat::with_tools(services);
    }
    std::fs::write(&store, serde_json::to_vec(&state)?)?;
    let model = desktop_with_files(
        Some(&data),
        Some(&project),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        services.with_live_store(store).with_media(Host),
        |_| panic!("unexpected submission"),
    )?;
    if attachments {
        schedule_driver(true, || attachment(0, 0));
    } else {
        schedule_driver(true, move || image(0, directory));
    }
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
