use super::runner::{self, Config};
use crate::assets;
use crate::views::{chat::native_turns::Turn, workspace::Workspace};
use bruhs_ui::zoom::px;
use bruhs_ui::Root;
use gpui::*;
use serde_json::{json, Value};
use std::{cell::RefCell, fs, path::Path, rc::Rc, time::Duration};

type Step = (&'static str, u64);

const LIVE: &[Step] = &[
    ("pending", 0),
    ("progress", 0),
    ("activity", 0),
    ("orphan", 1),
    ("done", 0),
];
const WIDE_LIVE: &[Step] = &[
    ("pending", 0),
    ("progress", 0),
    ("activity", 1),
    ("orphan", 2),
    ("done", 0),
];
const OPENED: &[Step] = &[
    ("turn", 0),
    ("thinking", 0),
    ("group", 0),
    ("read", 0),
    ("command", 0),
    ("failed", 0),
];
const CARDS: &[Step] = &[
    ("files", 0),
    ("edit", 0),
    ("write", 0),
    ("question", 0),
    ("wrapped", 0),
];
const TITLES: [(&str, &str); 3] = [
    ("Review the fruit counter.", ""),
    ("Review release", "Orchard"),
    ("Check logs", "Harbor"),
];

struct Scenes {
    size: (f32, f32),
    steps: &'static [Step],
    light: bool,
    model: Option<String>,
}

fn parse(args: &[String]) -> Result<(Scenes, Vec<String>), String> {
    let [width, set, scheme, model, rest @ ..] = args else {
        return Err(
            "Expected wide|compact live|opened|cards dark|light MODEL|none and the fixture options"
                .into(),
        );
    };
    let wide = match width.as_str() {
        "wide" => true,
        "compact" => false,
        _ => return Err("Expected wide or compact".into()),
    };
    let steps = match set.as_str() {
        "live" if wide => WIDE_LIVE,
        "live" => LIVE,
        "opened" => OPENED,
        "cards" => CARDS,
        _ => return Err("Expected live, opened or cards".into()),
    };
    let light = match scheme.as_str() {
        "dark" => false,
        "light" => true,
        _ => return Err("Expected dark or light".into()),
    };
    let scenes = Scenes {
        size: if wide { (1280., 820.) } else { (680., 720.) },
        steps,
        light,
        model: (model != "none").then(|| model.clone()),
    };
    Ok((scenes, rest.to_vec()))
}

fn write_threads(config: &Config, light: bool) -> Result<(), String> {
    if config.threads != TITLES.len() {
        return Err(format!("Use --threads {}", TITLES.len()));
    }
    let path = config.directory.join("desktop-state.json");
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    let mut state: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if light {
        state["appearance"] = json!({"scheme": "light"});
    }
    for (thread, (title, project)) in state["threads"]
        .as_array_mut()
        .ok_or("The fixture has no threads")?
        .iter_mut()
        .zip(TITLES)
    {
        let folder = if project.is_empty() {
            "General"
        } else {
            project
        };
        thread["title"] = json!(title);
        thread["project_name"] = json!(project);
        thread["project_path"] = json!(format!("/synthetic/native-performance/{folder}"));
        thread["pinned"] = json!(false);
        thread["pin_rank"] = Value::Null;
    }
    fs::write(path, state.to_string()).map_err(|e| e.to_string())
}

fn move_pointer_outside(window: &mut Window, cx: &mut App) {
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(-100.), px(-100.)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }),
        cx,
    );
}

fn save(window: &mut Window, directory: &Path, name: &str, cx: &mut App) {
    move_pointer_outside(window, cx);
    for _ in 0..6 {
        window.draw(cx).clear(cx);
    }
    window
        .render_to_image()
        .expect("render reference turn")
        .save(directory.join(format!("{name}.png")))
        .expect("save reference turn");
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let (scenes, rest) = parse(args)?;
    let config = Config::parse(&rest)?;
    runner::prepare_input(&config)?;
    write_threads(&config, scenes.light)?;
    gpui_platform::application()
        .with_assets(assets::DesktopAssets)
        .run(move |cx| {
            runner::initialize(&config, cx);
            let view = Rc::new(RefCell::new(None));
            let created = view.clone();
            let (width, height) = scenes.size;
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            let handle = cx
                .open_window(
                    WindowOptions {
                        focus: false,
                        show: false,
                        titlebar: Some(bruhs_ui::TitleBar::title_bar_options()),
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |window, cx| {
                        let workspace = cx.new(|cx| Workspace::new(window, cx));
                        *created.borrow_mut() = Some(workspace.clone());
                        cx.new(|cx| Root::new(workspace, window, cx))
                    },
                )
                .expect("chat fixture window");
            let workspace = view.borrow_mut().take().expect("chat workspace");
            AnyWindowHandle::from(handle)
                .update(cx, |_, window, cx| {
                    crate::motion::set_reduced_motion(true, cx);
                    let step = |name: &str, seconds, window: &mut Window, cx: &mut App| {
                        let turn = Turn {
                            model: scenes.model.clone(),
                            elapsed: Duration::from_secs(seconds),
                        };
                        workspace.update(cx, |ws, cx| ws.native_turn(name, &turn, cx));
                        save(window, &config.directory, name, cx);
                    };
                    if scenes.steps[0].0 != "pending" {
                        step("pending", 0, window, cx);
                    }
                    for (name, seconds) in scenes.steps {
                        step(name, *seconds, window, cx);
                    }
                    println!("CHAT_CAPTURED");
                    std::process::exit(0);
                })
                .expect("capture chat");
        });
    Err("The chat fixture closed before its captures finished".into())
}

#[cfg(test)]
mod tests;
