use super::linux::{find, get, key_press, value};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Page, Read, Server, Snapshot},
};
use gtk::{
    gdk::{keys::constants as key, ModifierType as Mod},
    glib,
    prelude::*,
};
use std::{
    cell::Cell,
    future::Future,
    pin::Pin,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const DRAFT: &str = "Keep this draft 🍊";
const PICKED: &str = "http://localhost:5173";
const TYPED: &str = "http://localhost:8080";

#[derive(Clone, Default)]
struct Browser(Arc<Mutex<Vec<String>>>);

impl Backend for Browser {
    fn preview_servers(&self) -> Vec<Server> {
        [3000, 5173]
            .into_iter()
            .map(|port| Server {
                port,
                command: "fixture".into(),
                pid: u32::from(port),
            })
            .collect()
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        self.0.lock().expect("browser log").push(url.to_owned());
        if url == PICKED {
            Err("Synthetic browser failure".into())
        } else {
            Ok(())
        }
    }

    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("unexpected project read")
    }

    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        panic!("unexpected task listener")
    }

    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected task stop")
    }

    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected task dismissal")
    }
}

fn draft(root: &gtk::Widget) {
    let editor = get::<gtk::TextView>(root, "draft");
    assert!(editor.is_focus());
    assert_eq!(value(&editor), DRAFT);
    assert!(find(root, "preview-url").is_none());
}

fn page(root: &gtk::Widget, expected: &str) {
    let address = get::<gtk::Entry>(root, "preview-url");
    assert!(address.is_focus());
    assert_eq!(address.text(), expected);
    assert!(find(root, "preview-browser-hint").is_some());
    assert!(find(root, "preview-error").is_none());
    assert!(find(root, "preview-servers").is_none());
    assert!(find(root, "preview-reload").is_none());
    assert!(find(root, "preview-page").is_none());
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Open,
    Picker,
    Selected,
    Failure,
    Cleared,
    Restored,
    Success,
}

fn advance(root: &gtk::Widget, browser: &Browser, step: Step) -> Option<Step> {
    let click = |key| get::<gtk::Button>(root, key).emit_clicked();
    let address = || get::<gtk::Entry>(root, "preview-url");
    match step {
        Step::Open => {
            if let Ok(expected) = std::env::var("GDK_BACKEND") {
                let backend = root.display().type_().name();
                assert!(
                    backend.to_lowercase().contains(&expected),
                    "expected {expected}, found {backend}"
                );
            }
            get::<gtk::TextView>(root, "draft")
                .buffer()
                .expect("draft buffer")
                .set_text(DRAFT);
            click("panel-toggle");
            assert!(get::<gtk::Button>(root, "panel-diff").is_focus());
            key_press(root, key::p, Mod::empty());
            assert!(address().is_focus());
            Some(Step::Picker)
        }
        Step::Picker => {
            let Some(list) = find(root, "preview-servers") else {
                return Some(step);
            };
            if !list.is_mapped() {
                return Some(step);
            }
            let table = list.downcast::<gtk::TreeView>().expect("listener picker");
            assert_eq!(table.model().expect("listeners").iter_n_children(None), 2);
            for bad in [
                "file:///private/fixture",
                "https://alice:secret@fixture.test/",
                "65536",
            ] {
                address().set_text(bad);
                address().emit_activate();
                assert!(address().is_focus());
                assert!(!get::<gtk::Label>(root, "preview-error")
                    .text()
                    .contains("secret"));
                assert!(find(root, "preview-external").is_none());
            }
            table.grab_focus();
            table.row_activated(
                &gtk::TreePath::from_indicesv(&[1]),
                &table.column(0).expect("listener column"),
            );
            Some(Step::Selected)
        }
        Step::Selected => {
            page(root, PICKED);
            assert!(browser.0.lock().expect("browser log").is_empty());
            address().set_text("8080");
            click("preview-external");
            Some(Step::Failure)
        }
        Step::Failure => {
            if find(root, "preview-error").is_none() {
                return Some(step);
            }
            assert_eq!(*browser.0.lock().expect("browser log"), [PICKED]);
            assert_eq!(address().text(), "8080");
            click("preview-clear");
            assert!(address().is_focus());
            assert!(address().text().is_empty());
            assert!(find(root, "preview-error").is_none());
            assert!(find(root, "preview-external").is_none());
            Some(Step::Cleared)
        }
        Step::Cleared => {
            if find(root, "preview-servers").is_none() {
                return Some(step);
            }
            address().set_text("8080");
            click("preview-go");
            page(root, TYPED);
            click("panel-add");
            key_press(root, key::Escape, Mod::empty());
            assert!(get::<gtk::Button>(root, "panel-add").is_focus());
            if find(root, "panel-resize").is_none() {
                key_press(root, key::Escape, Mod::empty());
            } else {
                click("panel-close");
            }
            draft(root);
            key_press(root, key::j, Mod::CONTROL_MASK | Mod::SHIFT_MASK);
            Some(Step::Restored)
        }
        Step::Restored => {
            page(root, TYPED);
            assert_eq!(*browser.0.lock().expect("browser log"), [PICKED]);
            click("preview-external");
            Some(Step::Success)
        }
        Step::Success => {
            if !get::<gtk::Button>(root, "preview-external").is_sensitive() {
                return Some(step);
            }
            assert_eq!(*browser.0.lock().expect("browser log"), [PICKED, TYPED]);
            assert!(find(root, "preview-error").is_none());
            click("panel-close");
            draft(root);
            None
        }
    }
}

pub(super) fn run() -> std::io::Result<()> {
    let project = bruhs_os::temp::tempdir()?;
    let browser = Browser::default();
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let model = desktop_with_files(
        None,
        Some(project.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(files).with_panel(browser.clone()),
        |_| unreachable!(),
    )?;
    let success = Rc::new(Cell::new(false));
    let done = success.clone();
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut step = Step::Open;
    let mut window = None;
    glib::timeout_add_local(Duration::from_millis(100), move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(Instant::now() < deadline, "GTK preview stalled at {step:?}");
            let root = window.get_or_insert_with(|| {
                gtk::Window::list_toplevels()
                    .into_iter()
                    .find(|w| find(w, "draft").is_some())
                    .expect("preview fixture window")
            });
            if let Some(next) = advance(root, &browser, step) {
                step = next;
                glib::ControlFlow::Continue
            } else {
                done.set(true);
                gtk::main_quit();
                glib::ControlFlow::Break
            }
        }))
        .unwrap_or_else(|_| std::process::exit(1))
    });
    peel::run("Peel preview", 720, 680, model)?;
    assert!(success.get(), "GTK preview closed before verification");
    println!("GTK preview passed");
    Ok(())
}
