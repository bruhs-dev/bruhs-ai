use super::*;
use std::{fs, path::PathBuf, time::Instant};

pub(super) fn check(mut args: impl Iterator<Item = String>) -> io::Result<()> {
    let dir = PathBuf::from(
        args.next()
            .ok_or_else(|| io::Error::other("Missing output path"))?,
    );
    fs::create_dir_all(&dir)?;
    let mut ui = Session::new(Gallery::default(), f64::from(WIDTH), f64::from(HEIGHT));
    let mut renderer = reference::Renderer::default();
    for name in ["controls", "review"] {
        if name == "review" {
            assert!(ui.input("review-mode", Input::Activate));
            assert!(ui.input("add", Input::Activate));
            assert_eq!(ui.model().state.selected, 1);
            assert_eq!(ui.model().state.count, 1);
        }
        let frame = renderer
            .render(&ui, 1., None)
            .map_err(|err| io::Error::other(format!("{err:?}")))?;
        frame.write_png(fs::File::create(dir.join(format!("{name}.png")))?)?;
        let mut dump = fs::File::create(dir.join(format!("{name}.txt")))?;
        for node in ui.nodes() {
            let label = node
                .control
                .accessibility_label()
                .unwrap_or_else(|| node.control.name());
            writeln!(
                dump,
                "{} {:?} {} {:?} {}",
                node.key,
                node.control.role(),
                node.control.is_enabled(),
                node.bounds,
                label
            )?;
        }
    }
    assert!(ui.input("composer", Input::Activate));
    assert!(ui.input("draft", Input::Edit("Review 🍊".into())));
    ui.set_focus(Some("draft"));
    assert!(ui.scroll_at(140., 240., 280.));
    let snapshot = ui.model().state.encode(ui.focused());
    let mut restored = Session::new(
        Gallery {
            state: State::decode(&snapshot).expect("valid snapshot"),
            ..Default::default()
        },
        f64::from(WIDTH),
        f64::from(HEIGHT),
    );
    assert_eq!(restored.take_focus(), Some("draft"));
    assert_eq!(restored.model().state.offset, 280.);
    assert_eq!(restored.model().state.draft, "Review 🍊");
    let start = Instant::now();
    for _ in 0..100 {
        assert!(ui.input("controls", Input::Activate));
        assert!(ui.input("composer", Input::Activate));
    }
    println!("switches_ms {:.4}", start.elapsed().as_secs_f64() * 1000.);
    Ok(())
}
