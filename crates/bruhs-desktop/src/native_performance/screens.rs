use super::runner::{self, Config};
use crate::assets;
use crate::views::workspace::{native_fixture::screens, Workspace};
use bruhs_ui::zoom::px;
use bruhs_ui::Root;
use gpui::*;
use serde_json::{json, Value};
use std::{cell::RefCell, fs, path::Path, rc::Rc, time::Duration};

const SETTINGS: [&str; 11] = [
    "appearance",
    "notifications",
    "keyboard",
    "voice",
    "providers",
    "projects",
    "source-control",
    "worktrees",
    "browser",
    "environments",
    "vault",
];
const TASKS: [&str; 5] = [
    "tasks-list",
    "tasks-board",
    "tasks-detail",
    "tasks-date",
    "tasks-delete",
];
const REVIEW: [(&str, bool, &str, bool); 4] = [
    ("review-open", false, "", false),
    ("review-find", false, "historical", false),
    ("review-viewed", true, "", false),
    ("review-git", false, "", true),
];

struct Scenes {
    width: f32,
    height: f32,
    panel: f32,
    review: bool,
}

fn parse(args: &[String]) -> Result<(Scenes, Vec<String>), String> {
    let [width, height, panel, group, rest @ ..] = args else {
        return Err("Expected WIDTH HEIGHT PANEL pages|review and the fixture options".into());
    };
    let number = |value: &String| {
        value
            .parse::<f32>()
            .map_err(|_| "Invalid size".to_string())
            .and_then(|n| {
                if (320.0..=4000.).contains(&n) {
                    Ok(n)
                } else {
                    Err("Unsupported size".into())
                }
            })
    };
    let review = match group.as_str() {
        "pages" => false,
        "review" => true,
        _ => return Err("Expected pages or review".into()),
    };
    let scenes = Scenes {
        width: number(width)?,
        height: number(height)?,
        panel: number(panel)?,
        review,
    };
    Ok((scenes, rest.to_vec()))
}

fn write_records(directory: &Path, panel: f32) -> Result<(), String> {
    for name in ["desktop-state.json", "input.json"] {
        let path = directory.join(name);
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        let mut state: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        state["work_items"] = screens::screen_tasks();
        state["right_panel_width"] = json!(panel);
        fs::write(&path, state.to_string()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

struct Driver<'a> {
    handle: AnyWindowHandle,
    workspace: &'a Entity<Workspace>,
    directory: &'a Path,
}

impl Driver<'_> {
    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        change: impl FnOnce(&mut Workspace, &mut Window, &mut Context<'_, Workspace>) -> T,
    ) -> T {
        self.handle
            .update(cx, |_, window, cx| {
                self.workspace.update(cx, |ws, cx| change(ws, window, cx))
            })
            .expect("screen fixture")
    }

    fn save(&self, cx: &mut AsyncApp, name: &str) {
        for _ in 0..4 {
            self.handle
                .update(cx, |_, window, cx| window.draw(cx).clear(cx))
                .expect("settle deferred layout");
        }
        self.handle
            .update(cx, |_, window, _| {
                window
                    .render_to_image()
                    .expect("render reference screen")
                    .save(self.directory.join(format!("{name}.png")))
                    .expect("save reference screen");
            })
            .expect("screen fixture");
    }

    async fn saved(&self, cx: &mut AsyncApp) {
        for _ in 0..200 {
            if self.update(cx, |ws, _, _| ws.screen_saved()) {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        panic!("the synthetic workspace did not save");
    }
}

async fn capture(scenes: &Scenes, driver: Driver<'_>, cx: &mut AsyncApp) {
    driver
        .handle
        .update(cx, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(-1.), px(-1.)),
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                }),
                cx,
            );
            crate::motion::set_reduced_motion(true, cx);
            assert_eq!(
                window.viewport_size(),
                size(px(scenes.width), px(scenes.height)),
                "the display has no room for this window"
            );
        })
        .expect("screen fixture");
    if scenes.review {
        driver.update(cx, |ws, window, cx| ws.native_toggle_panel(window, cx));
        for (name, viewed, query, working) in REVIEW {
            driver.update(cx, |ws, _, cx| ws.screen_review(viewed, query, working, cx));
            driver.save(cx, name);
        }
        return;
    }
    for page in SETTINGS {
        driver.update(cx, |ws, _, cx| ws.screen_settings(Some(page), cx));
        driver.save(cx, &format!("settings-{page}"));
    }
    driver.update(cx, |ws, _, cx| ws.screen_settings(None, cx));
    for name in TASKS {
        driver.update(cx, |ws, window, cx| ws.screen_task(name, window, cx));
        driver.saved(cx).await;
        driver.save(cx, name);
    }
    driver.update(cx, |ws, window, cx| ws.screen_task_done(window, cx));
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let (scenes, rest) = parse(args)?;
    let config = Config::parse(&rest)?;
    runner::prepare_input(&config)?;
    write_records(&config.directory, scenes.panel)?;
    let done = Rc::new(RefCell::new(false));
    let finished = done.clone();
    gpui_platform::application()
        .with_assets(assets::DesktopAssets)
        .run(move |cx| {
            runner::initialize(&config, cx);
            cx.activate(true);
            let view = Rc::new(RefCell::new(None));
            let created = view.clone();
            let bounds = size(px(scenes.width), px(scenes.height));
            let handle = cx
                .open_window(
                    WindowOptions {
                        titlebar: Some(bruhs_ui::TitleBar::title_bar_options()),
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None, bounds, cx,
                        ))),
                        ..Default::default()
                    },
                    |window, cx| {
                        window.set_window_title("bruhs - Screen fixture (temporary data)");
                        let workspace = cx.new(|cx| Workspace::new(window, cx));
                        *created.borrow_mut() = Some(workspace.clone());
                        cx.new(|cx| Root::new(workspace, window, cx))
                    },
                )
                .expect("screen fixture window");
            let workspace = view.borrow_mut().take().expect("screen workspace");
            let handle = AnyWindowHandle::from(handle);
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let driver = Driver {
                    handle,
                    workspace: &workspace,
                    directory: &config.directory,
                };
                capture(&scenes, driver, cx).await;
                handle
                    .update(cx, |_, window, cx| {
                        *finished.borrow_mut() = true;
                        println!("SCREENS_CAPTURED");
                        window.remove_window();
                        cx.quit();
                    })
                    .expect("capture screens");
            })
            .detach();
        });
    if *done.borrow() {
        Ok(())
    } else {
        Err("The screen fixture closed before its captures finished".into())
    }
}
