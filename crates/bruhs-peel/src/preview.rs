//! Offline development window for the desktop screens. No live service handles.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::Path,
};

#[cfg(test)]
mod compile_workspace;

#[path = "../../bruhs-ui/examples/gallery/inspect.rs"]
mod inspect;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) enum Event {
    Step(bool),
    Read(String),
    Exit,
}

struct Preview {
    app: Sidebar,
    inspector: Option<inspect::Inspector>,
    focus: Option<Key>,
    bounds: Rect,
    connected: bool,
    timing: bool,
}

const SCREENS: [(&str, dock::Page); 3] = [
    ("chat", dock::Page::Chat),
    ("tasks", dock::Page::Tasks),
    ("agenda", dock::Page::Calendar),
];

const FOCUS: &[Key] = &[
    "draft",
    "reply",
    "filter",
    "threads",
    "apps",
    "new",
    "task-new",
    "task-list",
    "agenda-new",
    "settings",
    "inspect-next",
    "inspect-prev",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    workspace: String,
    current: String,
    drafts: BTreeMap<String, String>,
    query: String,
    visible: bool,
    compact_detail: bool,
    screen: String,
    focus: Option<String>,
}

fn sample() -> String {
    serde_json::json!({
        "threads":[
            {"id":"welcome","title":"Release review","project_name":"","messages":[
                {"role":"user","content":"What changed in the editor?"},
                {"role":"assistant","content":"### Editor updates\n\nKeyboard navigation and **Unicode** drafts now work across tabs.\n\n```rust\nlet draft = \"Café 🍊\";\nassert!(!draft.is_empty());\n```\n\n- Check focus\n- Review the shortcuts"}
            ]},
            {"id":"planning","title":"Plan the next release","project_name":"","messages":[]}
        ],
        "idle_settle_days":0
    }).to_string()
}

impl Preview {
    fn open(initial: &str, dir: &Path) -> io::Result<Self> {
        let timing = initial.starts_with("new timing ");
        let saved = if let Some(screen) = initial.strip_prefix("new ") {
            Snapshot {
                workspace: sample(),
                current: "welcome".into(),
                drafts: BTreeMap::new(),
                query: String::new(),
                visible: true,
                compact_detail: true,
                screen: screen.strip_prefix("timing ").unwrap_or(screen).into(),
                focus: None,
            }
        } else {
            serde_json::from_str(
                initial
                    .strip_prefix("app1 ")
                    .ok_or_else(|| io::Error::other("Unknown workspace snapshot"))?,
            )?
        };
        let page = SCREENS
            .iter()
            .find(|(name, _)| *name == saved.screen)
            .ok_or_else(|| io::Error::other("Unsupported screen"))?
            .1;
        let source = dir.join("seed.json");
        std::fs::File::create_new(&source)?.write_all(saved.workspace.as_bytes())?;
        let mut app = workspace_copy::create_copy(&source, &dir.join("workspace.json"))?;
        if !app.threads.contains_key(&saved.current) {
            return Err(io::Error::other("Missing current thread"));
        }
        app.current = saved.current;
        for (id, value) in saved.drafts {
            app.threads
                .get_mut(&id)
                .ok_or_else(|| io::Error::other("Missing draft thread"))?
                .draft = value;
        }
        app.query = saved.query;
        app.visible = saved.visible;
        app.compact_detail = saved.compact_detail;
        app.dock.page = page;
        app.refresh();
        let focus = FOCUS
            .iter()
            .copied()
            .find(|&key| saved.focus.as_deref() == Some(key));
        Ok(Self {
            app,
            focus,
            inspector: None,
            connected: false,
            timing,
            bounds: Rect::default(),
        })
    }

    fn snapshot(&self, focus: Option<Key>) -> io::Result<String> {
        let app = &self.app;
        if app.rename.is_some() || app.dialog(self.bounds).is_some() {
            return Err(io::Error::other(
                "Finish editing or close the dialog before rebuilding",
            ));
        }
        let screen = SCREENS
            .iter()
            .find(|(_, page)| *page == app.dock.page)
            .ok_or_else(|| {
                io::Error::other("Return to Chat, Tasks or Agenda to restore this preview")
            })?
            .0;
        let state = Snapshot {
            workspace: app
                .workspace_copy
                .as_ref()
                .ok_or_else(|| io::Error::other("No workspace"))?
                .preview_bytes()?,
            current: app.current.clone(),
            screen: screen.into(),
            drafts: app
                .threads
                .iter()
                .filter(|(_, t)| !t.draft.is_empty())
                .map(|(id, t)| (id.clone(), t.draft.clone()))
                .collect(),
            query: app.query.clone(),
            visible: app.visible,
            compact_detail: app.compact_detail,
            focus: focus.filter(|k| FOCUS.contains(k)).map(str::to_owned),
        };
        Ok(format!("app1 {}", serde_json::to_string(&state)?))
    }

    fn listen(cx: &mut Context<Action>) {
        cx.latest("peel-preview", || {
            let mut line = String::new();
            Action::Preview(match io::stdin().read_line(&mut line) {
                Err(_) | Ok(0) => Event::Exit,
                Ok(_) => Event::Read(line.trim_end_matches(['\r', '\n']).into()),
            })
        });
    }

    fn body_bounds(&self, mut r: Rect) -> Rect {
        if self.timing {
            r.height = (r.height - 32.).max(0.);
        } else if self.inspector.is_some() {
            r.height = (r.height - 44.).max(0.);
        }
        r
    }
}

impl App for Preview {
    type Action = Action;
    fn start(&mut self, cx: &mut Context<Action>) {
        self.app.start(cx);
        self.app.select_current(cx);
        if let Some(key) = self.focus {
            cx.focus(key);
        }
        if self.connected {
            Self::listen(cx);
        }
    }
    fn theme(&self) -> Option<Theme> {
        self.app.theme()
    }
    fn scrollbar_style(&self) -> Option<ScrollbarStyle> {
        self.app.scrollbar_style()
    }
    fn input_style(&self, multiline: bool, background: Option<Rgb>) -> Option<ControlStyle> {
        self.app.input_style(multiline, background)
    }
    fn suspended_editor(&self) -> Option<(Key, u64)> {
        self.app.suspended_editor()
    }
    fn prepare_view(&mut self, bounds: Rect) {
        self.bounds = self.body_bounds(bounds);
        self.app.prepare_view(self.bounds);
    }
    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        self.app.dialog(self.body_bounds(bounds))
    }
    fn dialog_row(&self) -> Option<(Key, u64)> {
        self.app.dialog_row()
    }
    fn dialog_backdrop(&self) -> Option<(Rgb, u8)> {
        self.app.dialog_backdrop()
    }
    fn dialog_key(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        self.app.dialog_key(ch, focus)
    }
    fn cancel(&self, key: Key) -> Option<Action> {
        self.app.cancel(key)
    }
    fn page_punctuation(&self) -> bool {
        self.app.page_punctuation()
    }
    fn page_only(&self, action: &Action) -> bool {
        self.app.page_only(action)
    }
    fn dismiss_shortcut(&self, key: Shortcut, focus: Option<ShortcutFocus>) -> bool {
        self.app.dismiss_shortcut(key, focus)
    }
    fn page_key(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        self.app.page_key(ch, focus)
    }
    #[cfg(target_os = "macos")]
    fn control_return(&self, focus: Key) -> Option<Action> {
        self.app.control_return(focus)
    }
    fn shortcut_press(
        &self,
        key: Shortcut,
        focus: Option<ShortcutFocus>,
        selection: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<ShortcutPress<Action>> {
        self.app.shortcut_press(key, focus, selection)
    }
    fn label_double_clicked(&self, key: Key) -> Option<Action> {
        self.app.label_double_clicked(key)
    }
    fn move_row(&self, key: Key, id: u64, spot: RowSpot) -> Option<RowMove<Action>> {
        self.app.move_row(key, id, spot)
    }
    fn row_tooltip(&self, key: Key, id: u64) -> Option<RowTooltip> {
        self.app.row_tooltip(key, id)
    }
    fn view(&self) -> View<Action> {
        self.view_for(self.bounds)
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        let r = self.body_bounds(bounds);
        if self.timing {
            let enabled = self.app.preview_components.is_some()
                && self.app.components(false, false).dock.settings_first;
            let marker = spacer().height(32).background(Rgb::from_hex(if enabled {
                0x00ff00
            } else {
                0xff0000
            }));
            column([self.app.view_for(r), marker]).gap(0)
        } else if let Some(inspector) = &self.inspector {
            inspector.show(
                r,
                || self.app.view_for(r),
                Action::Preview(Event::Step(false)),
                Action::Preview(Event::Step(true)),
            )
        } else {
            self.app.view_for(r)
        }
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Preview(Event::Exit) => std::process::exit(0),
            Action::Preview(Event::Step(next)) => {
                if let Some(i) = &mut self.inspector {
                    i.step(next);
                }
            }
            Action::Preview(Event::Read(line)) => {
                if line == "snapshot" {
                    match self.snapshot(cx.focused()) {
                        Ok(saved) => println!("snapshot {saved}"),
                        Err(error) => println!("blocked {error}"),
                    }
                } else if self.app.install_components(&line) {
                    println!("styled");
                } else {
                    println!("invalid");
                }
                let _ = io::stdout().flush();
                Self::listen(cx);
            }
            other => self.app.update(other, cx),
        }
    }
}

/// Run the synthetic workspace preview over the development launcher's private pipe.
pub fn run() -> io::Result<()> {
    let mut initial = String::new();
    io::stdin().read_line(&mut initial)?;
    let dir = bruhs_os::temp::tempdir_in(
        std::env::current_exe()?
            .parent()
            .ok_or_else(|| io::Error::other("Missing preview directory"))?,
    )?;
    let mut model = Preview::open(initial.trim_end(), dir.path())?;
    model.connected = true;
    model.inspector = std::env::var_os("PEEL_INSPECT").map(|_| inspect::Inspector::default());
    if model.timing {
        peel::run("Peel latency", 1120, 720, model)
    } else {
        peel::run("Bruhs · Offline preview", 1280, 840, model)
    }
}
