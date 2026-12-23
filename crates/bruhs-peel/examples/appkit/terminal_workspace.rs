use super::{
    creation::capture,
    local_inbox::{type_field, write},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    terminal::{Shell, Status},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEvent, NSEventModifierFlags as Mod, NSEventType, NSTextInputClient,
    NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRange};
use std::{
    cell::Cell,
    path::PathBuf,
    task::{Context, Poll},
    time::{Duration, Instant},
};

struct History {
    identity: peel::DocumentId,
    offset: u16,
    live: bool,
}

impl Shell for History {
    fn poll(&mut self, _: &mut Context<'_>) -> Poll<Result<Status, String>> {
        if self.live {
            return Poll::Pending;
        }
        self.live = true;
        Poll::Ready(Ok(Status::Live))
    }
    fn input(&mut self, key: peel::DocumentKey) -> Result<(), String> {
        panic!("Unexpected input {key:?}")
    }
    fn scrollback(&self) -> Option<(u16, u16)> {
        Some((5000, self.offset))
    }
    fn scroll(&mut self, lines: i32) -> Result<(), String> {
        self.offset = u16::try_from((i32::from(self.offset) + lines).clamp(0, 5000))
            .expect("history position");
        Ok(())
    }
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        assert!(cols >= 2 && rows > 0);
        Ok(())
    }
    fn title(&self) -> String {
        "Orchard".into()
    }
    fn screen(&self) -> peel::TextSnapshot {
        let mut text = peel::TextBuffer::for_document(&self.identity);
        let style = peel::TextStyle {
            foreground: Some(peel::Rgb(238, 244, 228)),
            size: 13,
            ..Default::default()
        };
        text.push_styled("ready 🍊\n", style);
        for number in 0..10 {
            text.push_styled(
                &format!("Plot {:04}   Garden report\n", 5000 - self.offset + number),
                style,
            );
        }
        text.snapshot()
    }
}

fn drag(w: &NSWindow, key: &str, from: f64, distance: f64) {
    let view = control(w, key);
    let frame = view.convertRect_toView(view.bounds(), None);
    let y = frame.origin.y + from * frame.size.height;
    for (kind, at) in [
        (NSEventType::LeftMouseDown, y),
        (NSEventType::LeftMouseDragged, y + distance),
        (NSEventType::LeftMouseUp, y + distance),
    ] {
        let point = NSPoint::new(frame.origin.x + frame.size.width / 2., at);
        let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(kind,point,Mod::empty(),0.,w.windowNumber(),None,1,1,1.).expect("synthetic drag");
        w.sendEvent(&event);
    }
}

struct Scene {
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "terminal-resize",
            "terminal-taller",
            "panel-resize",
            "terminal-tab",
            "terminal-tab",
            "terminal-resize",
            "command-query",
            "terminal-chat",
            "terminal-chat",
            "terminal-chat",
            "terminal-chat",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let shot = |name: &str| capture(w, &self.dir, name);
        let shell = || {
            control(w, "terminal")
                .downcast::<NSTextView>()
                .expect("terminal output")
        };
        let selection = NSRange::new(6, 2);
        let label = |key| {
            NSAccessibility::accessibilityLabel(&*control(w, key))
                .expect("accessible name")
                .to_string()
        };
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                write(&chat, "Review ");
                press(w, "terminal-toggle");
            }
            1 => {
                assert_eq!(label("terminal-resize"), "Resize terminal drawer");
                assert_eq!(label("terminal-cite"), "Cite selection in composer");
                assert!(label("terminal-tab").contains("Orchard"));
                assert_eq!(label("terminal-scrollback"), "Terminal scrollback");
                shell().setSelectedRange(selection);
                shot("bottom");
                drag(w, "terminal-resize", 0.5, 96.);
            }
            2 => {
                assert!(
                    label("terminal-taller").contains("396"),
                    "{}",
                    label("terminal-taller")
                );
                assert_eq!(NSTextInputClient::selectedRange(&*shell()), selection);
                shot("resized");
                press(w, "terminal-move");
            }
            3 => {
                assert!(find_control(w, "terminal-resize").is_none());
                assert_eq!(NSTextInputClient::selectedRange(&*shell()), selection);
                shot("side");
                w.setContentSize(objc2_foundation::NSSize::new(768., 740.));
            }
            4 => {
                for key in [
                    "terminal-tab",
                    "terminal-close",
                    "terminal-cite",
                    "terminal-new",
                    "terminal-move",
                    "terminal-hide",
                ] {
                    assert!(control(w, key).frame().size.width >= 24., "{key} clipped");
                }
                shot("narrow-side");
                w.setContentSize(objc2_foundation::NSSize::new(1280., 860.));
            }
            5 => {
                assert_eq!(NSTextInputClient::selectedRange(&*shell()), selection);
                press(w, "terminal-move");
            }
            6 => {
                assert!(label("terminal-taller").contains("396"));
                assert!(shortcut(w, "k", 40, false));
            }
            7 => {
                type_field(w, "command-query", "shells, no thread needed");
                enter(w);
            }
            8 => {
                assert!(find_control(w, "draft").is_none());
                assert!(w.firstResponder().as_deref() == Some(&*shell()));
                shot("standalone");
                send_key(w, "\u{f729}", 115, Mod::Command | Mod::Shift);
            }
            9 => {
                assert!(shell().string().to_string().contains("Plot 0000"));
                shot("history");
                send_key(w, "\u{f72b}", 119, Mod::Command | Mod::Shift);
            }
            10 => {
                assert!(shell().string().to_string().contains("Plot 5000"));
                drag(w, "terminal-scrollback", 0.03, 180.);
            }
            11 => {
                assert!(!shell().string().to_string().contains("Plot 5000"));
                shell().setSelectedRange(selection);
                shot("selection");
                press(w, "terminal-cite");
            }
            12 => {
                assert!(draft(w)
                    .string()
                    .to_string()
                    .starts_with("Review Terminal excerpt, Orchard"));
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                shot("citation");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Terminal stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(145)).expect("delay"),
                    move || self.drive(next),
                )
                .expect("drive Terminal");
            return;
        }
        if result.is_ok() {
            println!("AppKit Terminal workspace passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let launched = Cell::new(false);
    let services=super::chat::with_tools(DesktopServices::from(FileStore::new(|_,_|unreachable!(),|_|false)))
        .with_terminal(move|location|{
            assert!(!launched.replace(true),"Duplicate launch");
            assert!(location.prefill.is_none() && location.script.is_none());
            Box::new(History{identity:Default::default(),offset:0,live:false})
        })
        .with_appearance(&serde_json::json!({"scheme":"dark"}))
        .with_custom_themes(Some(serde_json::json!({"dark":"grove-test","themes":[{"bruhs-theme":1,"name":"Grove test","modes":{"dark":{"terminal":"#133320","terminal-selection":"#70401a","terminal-scrollbar":"#ffb180"}}}]})));
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 860, model)
}
