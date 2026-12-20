use super::super::mac::press_text;
use super::{after, control, save_window, test_window, PathBuf, CAPTION_READS};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSSize, NSString};
use objc2_web_kit::WKWebView;
use std::sync::atomic::Ordering;

pub(super) fn silence() -> Vec<u8> {
    let mut bytes = Vec::from(*b"RIFF");
    bytes.extend(8036_u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(8000_u32.to_le_bytes());
    bytes.extend(8000_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(8_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(8000_u32.to_le_bytes());
    bytes.resize(8044, 128);
    bytes
}

fn mounted(window: &NSWindow) -> Option<Retained<WKWebView>> {
    let mut views = control(window, "reply")
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<WKWebView>().ok());
    let first = views.next();
    assert!(views.next().is_none());
    first
}

pub(super) fn open(directory: PathBuf) {
    let window = test_window();
    assert!(mounted(&window).is_none());
    press_text(&window, "reply", "Show audio · Voice memo");
    after(0, move |step| ready(step, directory, false));
}

fn ready(step: usize, directory: PathBuf, video: bool) {
    let window = test_window();
    assert!(step < 420, "preview never decoded, video={video}");
    let Some(player) = mounted(&window) else {
        return after(step, move |step| ready(step, directory, video));
    };
    // SAFETY: The test reads the preview from the main thread that owns it.
    let (loading, title) = unsafe { (player.isLoading(), player.title()) };
    if loading
        || title.is_none_or(|title| title.to_string() != if video { "video" } else { "audio" })
    {
        if !loading && step.is_multiple_of(5) {
            let script = NSString::from_str(if video {
                r#"{
                    const video = document.querySelector('video');
                    if (video && video.textTracks.length === 1) {
                        const track = video.textTracks[0];
                        if (track.mode === 'disabled') track.mode = 'hidden';
                        if (video.controls && video.paused && video.videoWidth === 80 && video.videoHeight === 48
                            && video.poster.startsWith('data:image/')
                            && track.kind === 'captions' && track.language === 'en'
                            && track.cues?.length === 1 && track.cues[0].text === 'Fresh mint') {
                            document.title = 'video';
                        }
                    }
                }"#
            } else {
                "var a=document.querySelector('audio'); if(a && a.controls && a.paused && a.duration===1) document.title='audio';"
            });
            // SAFETY: The action runs on the main thread in this synthetic page. No completion is requested.
            unsafe {
                player.evaluateJavaScript_completionHandler(&script, None);
            }
        }
        return after(step, move |step| ready(step, directory, video));
    }
    if video {
        assert_eq!(CAPTION_READS.load(Ordering::SeqCst), 1);
        assert_eq!(player.frame().size.height, 360.);
        player.scrollRectToVisible(player.bounds());
        return after(0, move |step| close(step, directory, true));
    }
    assert_eq!(player.frame().size.height, 56.);
    let original = (
        Retained::as_ptr(&player) as usize,
        player.frame().size.width,
    );
    window.setContentSize(NSSize::new(920., 720.));
    after(0, move |step| resized(step, original, directory));
}

fn resized(step: usize, original: (usize, f64), directory: PathBuf) {
    let window = test_window();
    let player = mounted(&window).expect("mounted after resize");
    assert_eq!(Retained::as_ptr(&player) as usize, original.0);
    if step < 10 || player.frame().size.width >= original.1 {
        assert!(step < 120, "media preview did not shrink");
        return after(step, move |step| resized(step, original, directory));
    }
    assert!(player.frame().size.width > 100.);
    player.scrollRectToVisible(player.bounds());
    after(0, move |step| close(step, directory, false));
}

fn close(step: usize, directory: PathBuf, video: bool) {
    if step < 12 {
        return after(step, move |step| close(step, directory, video));
    }
    let window = test_window();
    let player = mounted(&window).expect("mounted after scrolling");
    assert!(player.visibleRect().size.height >= player.frame().size.height - 1.);
    if video {
        save_window(&window, &directory.join("inline-video.png"));
        press_text(&window, "reply", "View PDF · Sample");
        after(0, pdf);
    } else {
        save_window(&window, &directory.join("inline-audio.png"));
        assert_eq!(CAPTION_READS.load(Ordering::SeqCst), 0);
        press_text(&window, "reply", "Load external media · Mint");
        after(0, move |step| ready(step, directory, true));
    }
}

fn closed(step: usize) {
    let window = test_window();
    if mounted(&window).is_some() {
        assert!(step < 90, "player stayed mounted after close");
        return after(step, closed);
    }
    assert_eq!(CAPTION_READS.load(Ordering::SeqCst), 1);
    println!(
        "AppKit inline image and thread find captured, audio resized, video decoded and closed, PDF rendered"
    );
    std::process::exit(0);
}

pub(super) fn red_pdf() -> Vec<u8> {
    use std::fmt::Write;
    let mut doc = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    let paint = "1 0 0 rg 0 0 360 360 re f\n";
    for body in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 360 360] /Resources << >> /Contents 4 0 R >>",
        &format!("<< /Length {} >>\nstream\n{paint}endstream", paint.len()),
    ] {
        offsets.push(doc.len());
        writeln!(doc, "{} 0 obj\n{body}\nendobj", offsets.len()).expect("write PDF fixture");
    }
    let xref = doc.len();
    doc.push_str("xref\n0 5\n0000000000 65535 f \n");
    for offset in offsets {
        writeln!(doc, "{offset:010} 00000 n ").expect("write PDF fixture");
    }
    writeln!(
        doc,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .expect("write PDF fixture");
    doc.into_bytes()
}

fn pdf(step: usize) {
    use objc2_app_kit::{NSBitmapImageRep, NSImage};
    use objc2_foundation::NSError;
    let window = test_window();
    assert!(step < 420, "PDF preview did not paint the red page");
    let Some(player) = mounted(&window) else {
        return after(step, pdf);
    };
    // SAFETY: This is the main-thread preview belonging to the test window.
    let loading = unsafe { player.isLoading() };
    if player.frame().size.height != 480. || loading || !step.is_multiple_of(10) {
        return after(step, pdf);
    }
    player.scrollRectToVisible(player.bounds());
    let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit keeps the snapshot alive for this completion.
        let center = unsafe { image.as_ref() }
            .and_then(|i| i.TIFFRepresentation())
            .and_then(|data| NSBitmapImageRep::imageRepWithData(&data))
            .and_then(|rep| rep.colorAtX_y(rep.pixelsWide() / 2, rep.pixelsHigh() / 2));
        if center.is_some_and(|c| c.redComponent() > 0.8 && c.greenComponent() < 0.3) {
            press_text(&test_window(), "reply", "Close preview · Sample");
            after(0, closed);
        } else {
            after(step, pdf);
        }
    });
    // SAFETY: WebKit copies the block and delivers the image on the main thread.
    unsafe { player.takeSnapshotWithConfiguration_completionHandler(None, &done) };
}
