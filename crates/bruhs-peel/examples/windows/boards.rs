use super::*;
use crate::board_fixture::{fixture, Store};
use bruhs_models::whiteboard::{Color, Rect, ShapeKind};
use windows_sys::Win32::{
    Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
    UI::HiDpi::GetDpiForWindow,
};

static UNDO: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

unsafe extern "system" fn undo(_: HWND, _: u32, timer: usize, _: u32) {
    let canvas = UNDO.load(Ordering::Acquire);
    if !canvas.is_null() {
        // SAFETY: This fixture keeps the canvas mounted until press_control restores the UI thread's keyboard state.
        unsafe { press_control(timer, canvas, VK_Z) };
    }
}

fn wait<T>(step: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(result) = poll() {
            return result;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "Whiteboard stalled at {step}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn focused(root: HWND, class: &str, prefix: &str) -> HWND {
    wait(&format!("focus on {class} {prefix}"), || {
        let view = focus(root);
        let mut name = [0; 32];
        // SAFETY: Inspect only direct children of the synthetic window. The class buffer holds 32 UTF-16 units.
        unsafe {
            if view.is_null() || GetParent(view) != root || IsWindowEnabled(view) == 0 {
                return None;
            }
            let len = GetClassNameW(view, name.as_mut_ptr(), 32);
            let class_name = String::from_utf16_lossy(&name[..usize::try_from(len).ok()?]);
            (class_name.eq_ignore_ascii_case(class)
                && (prefix.is_empty() || value(view).starts_with(prefix)))
            .then_some(view)
        }
    })
}

fn key(root: HWND, view: HWND, code: u16) {
    assert_eq!(focus(root), view);
    // SAFETY: Post only to a focused control of this fixture, using the host's normal dispatch loop.
    unsafe {
        assert_ne!(PostMessageW(view, WM_KEYDOWN, usize::from(code), 1), 0);
    }
}

fn pixel(dpi: u32, coordinate: u32) -> i32 {
    i32::try_from((coordinate * dpi + 48) / 96).expect("device coordinate")
}

fn draw(canvas: HWND, dpi: u32) -> Rect {
    let point =
        |x, y| isize::try_from((pixel(dpi, y) << 16) | pixel(dpi, x)).expect("client point");
    // SAFETY: Synthetic left-button drag in the live canvas, with both coordinates in client pixels.
    unsafe {
        SendMessageW(canvas, WM_LBUTTONDOWN, 1, point(80, 64));
        SendMessageW(canvas, WM_MOUSEMOVE, 1, point(208, 144));
        SendMessageW(canvas, WM_LBUTTONUP, 0, point(208, 144));
    }
    let unit = |at| f64::from(pixel(dpi, at)) / (f64::from(dpi) / 96.);
    let (x, y) = (unit(80), unit(64));
    Rect::new(x, y, 208. - x, 144. - y)
}

fn paint(canvas: HWND, dpi: u32, paper: Color, fill: Color) {
    let matches = |pixel: u32, expected: Color| {
        let [r, g, b, _] = pixel.to_le_bytes();
        pixel != u32::MAX
            && r.abs_diff(expected.r) <= 4
            && g.abs_diff(expected.g) <= 4
            && b.abs_diff(expected.b) <= 4
    };
    assert_ne!(paper, fill);
    let mut previous = None;
    wait("painted rectangle", || {
        // SAFETY: Only read the client area of this fixture's canvas and release its DC on the same thread.
        let samples = unsafe {
            let dc = GetDC(canvas);
            assert!(!dc.is_null());
            let sample = |x| GetPixel(dc, pixel(dpi, x), pixel(dpi, 104));
            let pair = (sample(32), sample(144));
            ReleaseDC(canvas, dc);
            pair
        };
        if previous != Some(samples) {
            eprintln!("Canvas sampled {samples:x?}, expected {paper:?} and {fill:?}");
            previous = Some(samples);
        }
        (matches(samples.0, paper) && matches(samples.1, fill)).then_some(())
    });
}

fn saved(root: HWND, store: &Store, revision: u64, rect: Rect) -> (Color, Color) {
    let back = child(root, "Button", Some("All boards"), null_mut());
    let doc = wait(&format!("saving revision {revision}"), || {
        let doc = store.saved.lock().expect("board fixture lock").clone()?;
        // SAFETY: The fixture keeps the board header mounted throughout all saves.
        (doc.revision >= revision && unsafe { IsWindowEnabled(back) } != 0).then_some(doc)
    });
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.title, "Untitled board");
    assert_eq!(doc.shapes.len(), 1);
    let shape = doc.shapes.values().next().expect("saved rectangle");
    assert!(matches!(shape.kind, ShapeKind::Rectangle));
    assert_eq!(shape.rect, rect);
    (doc.background, shape.style.fill.expect("filled rectangle"))
}

fn check(title: &str, store: &Store) {
    let root = parent(title);
    click(root, "Chat");
    let apps = focused(root, "ListBox", "");
    key(root, apps, VK_UP);
    key(root, apps, VK_RETURN);
    focused(root, "Button", "New board");
    click(root, "New board");
    let canvas = focused(root, "Static", "Whiteboard canvas.");
    // SAFETY: Search only this fixture's toolbar, which omits key hints at narrow widths.
    let compact =
        unsafe { !FindWindowExW(root, null_mut(), w!("Button"), w!("Rectangle")).is_null() };
    click(root, if compact { "Rectangle" } else { "Rectangle  r" });
    assert_eq!(focus(root), canvas);
    assert!(value(canvas).contains(". Rectangle."));
    // SAFETY: The canvas is a live child of this process's synthetic project window.
    let dpi = unsafe { GetDpiForWindow(canvas) };
    assert_ne!(dpi, 0);
    let rect = draw(canvas, dpi);
    let (paper, fill) = saved(root, store, 1, rect);
    paint(canvas, dpi, paper, fill);
    key(root, canvas, VK_RIGHT);
    saved(
        root,
        store,
        2,
        Rect {
            x: rect.x + 1.,
            ..rect
        },
    );
    assert_eq!(focus(root), canvas);
    UNDO.store(canvas, Ordering::Release);
    wait("Ctrl+Z keyboard restoration", || {
        SENT.load(Ordering::Acquire).then_some(())
    });
    saved(root, store, 3, rect);
    assert_eq!(focus(root), canvas);
    click(root, "Commands");
    let search = focused(root, "Edit", "");
    type_text(search, "Rename board");
    key(root, search, VK_RETURN);
    let field = focused(root, "Edit", "Untitled board");
    type_text(field, "Discard this");
    assert_eq!(value(field), "Discard this");
    key(root, field, VK_ESCAPE);
    assert_eq!(
        focused(root, "Static", "Whiteboard canvas. Untitled board."),
        canvas
    );
    saved(root, store, 3, rect);
    // SAFETY: Only close the synthetic top-level window whose ownership parent verified.
    unsafe { assert_ne!(PostMessageW(root, WM_CLOSE, 0, 0), 0) };
}

pub(crate) fn run(title: &str) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let (store, model) = fixture(root.path())?;
    // SAFETY: This timer runs on the fixture's UI thread and is canceled by press_control.
    assert_ne!(unsafe { SetTimer(null_mut(), 0, 50, Some(undo)) }, 0);
    let target = title.to_owned();
    let worker = std::thread::spawn(move || {
        if std::panic::catch_unwind(|| check(&target, &store)).is_err() {
            std::process::exit(1);
        }
    });
    peel::run(title, 1280, 820, model)?;
    worker.join().expect("Windows whiteboard");
    println!("Win32 whiteboards passed");
    Ok(())
}
