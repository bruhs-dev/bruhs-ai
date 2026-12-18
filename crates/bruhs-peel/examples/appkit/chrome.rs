use super::mac::{control, press, schedule_driver, test_window};
use objc2_app_kit::{NSWindowButton, NSWindowStyleMask, NSWindowTitleVisibility};
use objc2_foundation::NSSize;
use std::path::PathBuf;

fn inspect(folder: &std::path::Path, name: &str, full: bool) {
    let window = test_window();
    let content = window.contentView().expect("window content");
    let mask = window.styleMask();
    let brand = control(&window, "brand-mark");
    let frame = brand.convertRect_toView(brand.bounds(), Some(&content));
    println!(
        "{name} frame {:?} content {:?} brand {:?}",
        window.frame(),
        content.bounds(),
        frame
    );
    // SAFETY: The main-thread window owns its content and frame during capture.
    let root = unsafe { content.superview() }.expect("window frame");
    super::mac::save_view(&root, &folder.join(format!("{name}.png")));
    assert!(
        mask.contains(NSWindowStyleMask::FullSizeContentView),
        "native title strip still occupies space"
    );
    assert_eq!(window.titleVisibility(), NSWindowTitleVisibility::Hidden);
    assert!(window.titlebarAppearsTransparent());
    assert_eq!(window.title().to_string(), "Peel checks");
    assert_eq!(mask.contains(NSWindowStyleMask::FullScreen), full);
    assert_eq!(frame.origin.x, if full { 8. } else { 88. });
    if !full {
        assert_eq!(window.frame().size, content.bounds().size);
        let mut end = 0.;
        for kind in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            let button = window
                .standardWindowButton(kind)
                .expect("standard window button");
            let bounds = button.convertRect_toView(button.bounds(), Some(&content));
            let y = content.bounds().size.height - bounds.origin.y - bounds.size.height;
            println!("window button x={} y={y}", bounds.origin.x);
            assert!(bounds.origin.x >= end && (y - 15.).abs() <= 0.5);
            if kind == NSWindowButton::CloseButton {
                assert_eq!(bounds.origin.x, 12.);
            }
            end = bounds.origin.x + bounds.size.width;
        }
        assert!(end < frame.origin.x);
    }
}

fn check(folder: PathBuf, phase: u8, fullscreen: bool) {
    let result = std::panic::catch_unwind(|| {
        let window = test_window();
        match phase {
            0 => {
                inspect(&folder, "window", false);
                window.setContentSize(NSSize::new(1000., 700.));
                inspect(&folder, "resized", false);
                press(&window, "toggle");
                let toggle = control(&window, "toggle");
                assert!(
                    toggle
                        .convertRect_toView(toggle.bounds(), window.contentView().as_deref())
                        .origin
                        .x
                        >= 88.
                );
                press(&window, "toggle");
                if !fullscreen {
                    std::process::exit(0);
                }
            }
            1 => inspect(&folder, "fullscreen", true),
            _ => {
                inspect(&folder, "restored", false);
                std::process::exit(0);
            }
        }
        window.toggleFullScreen(None);
    });
    if result.is_err() {
        std::process::exit(1);
    }
    dispatch2::DispatchQueue::main()
        .after(
            dispatch2::DispatchTime::try_from(std::time::Duration::from_secs(2))
                .expect("bounded transition delay"),
            move || check(folder, phase + 1, fullscreen),
        )
        .expect("schedule full screen check");
}

pub(super) fn run(folder: PathBuf, fullscreen: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    schedule_driver(true, move || check(folder, 0, fullscreen));
    peel::run("Peel checks", 1280, 900, bruhs_peel::sidebar())
}
