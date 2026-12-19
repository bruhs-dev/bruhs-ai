use super::{clocks::CpuClock, FixtureMode, Service};
use crate::views::workspace::{
    native_fixture::{self, NativeAction},
    Workspace,
};
use crate::{app_state::DesktopState, assets, theme};
use bruhs_ui::zoom::px;
use bruhs_ui::Root;
use gpui::*;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Config {
    pub(super) directory: PathBuf,
    pub(super) threads: usize,
    pub(super) samples: usize,
    pub(super) warmups: usize,
    pub(super) cpu: bool,
    visual: bool,
    inline: bool,
    conversation: bool,
    keep_input: bool,
}

impl Config {
    pub(super) fn parse(args: &[String]) -> Result<Self, String> {
        let mut directory = None;
        let mut threads = None;
        let mut samples = 30;
        let mut warmups = 5;
        let mut cpu = false;
        let mut visual = false;
        let mut inline = false;
        let mut conversation = false;
        let mut keep_input = false;
        let mut iter = args.iter();
        while let Some(flag) = iter.next() {
            match flag.as_str() {
                "--cpu" => cpu = true,
                "--keep-input" => keep_input = true,
                "--visual-reference" if cfg!(feature = "visual-reference") => visual = true,
                "--visual-inline" if cfg!(feature = "visual-reference") => {
                    visual = true;
                    inline = true;
                }
                "--visual-conversation" if cfg!(feature = "visual-reference") => {
                    visual = true;
                    conversation = true;
                }
                "--fixture-dir" => {
                    directory = Some(PathBuf::from(
                        iter.next().ok_or("Missing fixture directory")?,
                    ))
                }
                "--threads" | "--samples" | "--warmups" => {
                    let value: usize = iter
                        .next()
                        .ok_or("Missing numeric option")?
                        .parse()
                        .map_err(|_| "Invalid numeric option")?;
                    match flag.as_str() {
                        "--threads" => threads = Some(value),
                        "--samples" => samples = value,
                        _ => warmups = value,
                    }
                }
                _ => return Err(format!("Unknown native fixture option {flag}")),
            }
        }
        let directory = directory
            .ok_or("--fixture-dir is required")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let temporary = std::env::temp_dir()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if directory.parent() != Some(temporary.as_path())
            || !directory
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("bruhs-native-perf-"))
        {
            return Err(
                "Use a new bruhs-native-perf-* directory directly in the OS temporary directory"
                    .into(),
            );
        }
        if fs::read_dir(&directory)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err("The native fixture directory must be empty".into());
        }
        let threads = threads.ok_or("--threads is required")?;
        if !(1..=2048).contains(&threads) || !(1..=100).contains(&samples) || warmups > 10 {
            return Err("Native fixture counts exceed their supported bounds".into());
        }
        Ok(Self {
            directory,
            threads,
            samples,
            warmups,
            cpu,
            visual,
            inline,
            conversation,
            keep_input,
        })
    }
}

struct Run {
    config: Config,
    workspace: Entity<Workspace>,
    window: WindowHandle<Root>,
    initial: Value,
    action_index: usize,
    iteration: usize,
    rows: BTreeMap<String, Vec<Value>>,
    collector: Option<gpui::profiler::FrameTimingCollector>,
    completion: Rc<RefCell<Option<Result<Value, String>>>>,
    began: Instant,
}

type SharedRun = Rc<RefCell<Run>>;

// This dependency invokes each callback before that request's draw. A second
// callback is required to observe the intervening native draw/present opportunity.
pub(super) fn after_two_frames(
    window: &Window,
    callback: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    window.on_next_frame(move |window, _| window.on_next_frame(callback));
}

#[cfg(feature = "visual-reference")]
fn drag_reference_panel(run: SharedRun, window: &mut Window, cx: &mut App) {
    let start = point(px(742.), px(300.));
    let end = point(px(642.), px(300.));
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let events = [
        PlatformInput::MouseMove(MouseMoveEvent {
            position: start,
            pressed_button: None,
            modifiers,
        }),
        PlatformInput::MouseDown(MouseDownEvent {
            position: start,
            button,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: end,
            pressed_button: Some(button),
            modifiers,
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            position: end,
            button,
            modifiers,
            click_count: 1,
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(-1.), px(-1.)),
            pressed_button: None,
            modifiers,
        }),
    ];
    fn step(
        run: SharedRun,
        mut events: impl Iterator<Item = PlatformInput> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.defer(cx, move |window, cx| {
            window.draw(cx).clear(cx);
            if let Some(event) = events.next() {
                window.dispatch_event(event, cx);
                window.refresh();
                step(run, events, window, cx);
                return;
            }
            let workspace = run.borrow().workspace.clone();
            workspace.read(cx).verify_resized_panel(cx);
            window
                .render_to_image()
                .expect("render dragged panel")
                .save(run.borrow().config.directory.join("panel-resized.png"))
                .expect("save dragged panel");
            for (name, viewed, query, working) in [
                ("review-open", false, "", false),
                ("review-find", false, "historical", false),
                ("review-viewed", true, "", false),
                ("review-git", false, "", true),
            ] {
                workspace.update(cx, |ws, cx| {
                    ws.native_review_scene(viewed, query, working, cx)
                });
                window.draw(cx).clear(cx);
                window
                    .render_to_image()
                    .expect("render review")
                    .save(run.borrow().config.directory.join(format!("{name}.png")))
                    .expect("save review");
            }
            workspace.update(cx, |ws, cx| ws.native_toggle_panel(window, cx));
            window.draw(cx).clear(cx);
            let directory = run.borrow().config.directory.clone();
            let mut expected = run.borrow().initial.clone();
            assert_eq!(expected["right_panel_width"], json!(540.0));
            expected["right_panel_width"] = json!(640.0);
            workspace.update(cx, |ws, cx| ws.native_rename_scene(true, window, cx));
            window.draw(cx).clear(cx);
            window
                .render_to_image()
                .expect("render Rename scene")
                .save(directory.join("rename.png"))
                .expect("save Rename scene");
            workspace.update(cx, |ws, cx| ws.native_rename_scene(false, window, cx));
            window.draw(cx).clear(cx);
            for (name, custom) in [("snooze-options", false), ("snooze-custom", true)] {
                workspace.update(cx, |ws, cx| ws.native_snooze_scene(custom, window, cx));
                window.draw(cx).clear(cx);
                workspace
                    .read(cx)
                    .verify_native_action(NativeAction::ShowSidebar, &expected, cx);
                window
                    .render_to_image()
                    .expect("render Snooze scene")
                    .save(directory.join(format!("{name}.png")))
                    .expect("save Snooze scene");
            }
            finish(run, window, cx);
        });
    }
    step(run, events.into_iter(), window, cx);
}

#[cfg(feature = "visual-reference")]
fn conversation(run: SharedRun, window: &mut Window, cx: &mut App, frames: usize) {
    if frames < 30 {
        return after_two_frames(window, move |window, cx| {
            window.refresh();
            conversation(run, window, cx, frames + 1)
        });
    }
    let outside = point(px(-1.), px(-1.));
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: outside,
            modifiers: Modifiers::default(),
            pressed_button: None,
        }),
        cx,
    );
    window.blur(cx);
    window.draw(cx).clear(cx);
    let (workspace, directory, threads) = {
        let state = run.borrow();
        (
            state.workspace.clone(),
            state.config.directory.clone(),
            state.config.threads,
        )
    };
    let messages = workspace.read(cx).native_message_count(cx);
    assert_eq!(messages, 4, "the conversation fixture did not load");
    window
        .render_to_image()
        .expect("render conversation")
        .save(directory.join("conversation.png"))
        .expect("save conversation");
    let result = json!({"threads":threads,"scene":"conversation","messages":messages,
        "viewport_width":f32::from(window.viewport_size().width),
        "viewport_height":f32::from(window.viewport_size().height),
        "scale_factor":window.scale_factor()});
    println!("NATIVE_VISUAL_RESULT {result}");
    *run.borrow().completion.borrow_mut() = Some(Ok(result));
    window.remove_window();
    cx.quit();
}

#[cfg(feature = "visual-reference")]
fn reference(run: SharedRun, window: &mut Window, cx: &mut App) {
    let (workspace, action, directory, initial) = {
        let state = run.borrow();
        (
            state.workspace.clone(),
            NativeAction::ALL[state.action_index],
            state.config.directory.clone(),
            state.initial.clone(),
        )
    };
    workspace.update(cx, |workspace, cx| {
        workspace.prepare_native_action(action, window, cx)
    });
    window.draw(cx).clear(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.dispatch_native_action(action, window, cx)
    });
    let handle = AnyWindowHandle::from(run.borrow().window);
    cx.defer(move |cx| {
        handle
            .update(cx, |_, window, cx| {
                let outside = point(px(-1.), px(-1.));
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: outside,
                        modifiers: Modifiers::default(),
                        pressed_button: None,
                    }),
                    cx,
                );
                window.draw(cx).clear(cx);
                assert_eq!(
                    window.mouse_position(),
                    outside,
                    "a pointer over the fixture can change the reference image"
                );
                let validation = workspace
                    .read(cx)
                    .verify_native_action(action, &initial, cx);
                window
                    .render_to_image()
                    .expect("render reference scene")
                    .save(directory.join(format!("{}.png", action.label())))
                    .expect("save reference scene");
                let sample = json!({"validation":validation,
                "viewport_width":f32::from(window.viewport_size().width),
                "viewport_height":f32::from(window.viewport_size().height),
                "scale_factor":window.scale_factor()});
                let mut state = run.borrow_mut();
                state.rows.insert(action.label().into(), vec![sample]);
                state.action_index += 1;
                let done = state.action_index == NativeAction::ALL.len();
                let capture_sidebar = done && state.config.threads >= 2;
                let inline = state.config.inline;
                drop(state);
                if capture_sidebar && inline {
                    workspace.update(cx, |ws, cx| ws.native_hide_inline_details(window, cx));
                    window.draw(cx).clear(cx);
                    let mut expected = initial;
                    expected["hidden_inline_thread_details"] =
                        json!([expected["active_thread_id"]]);
                    workspace
                        .read(cx)
                        .verify_native_action(action, &expected, cx);
                    window
                        .render_to_image()
                        .expect("render hidden details")
                        .save(directory.join("inline-hidden.png"))
                        .expect("save hidden details");
                } else if capture_sidebar {
                    workspace.update(cx, |ws, cx| ws.native_keyboard_scene(true, cx));
                    window.draw(cx).clear(cx);
                    window.draw(cx).clear(cx);
                    window
                        .render_to_image()
                        .expect("render Keyboard shortcuts")
                        .save(directory.join("keyboard.png"))
                        .expect("save Keyboard shortcuts");
                    for page in ["notifications", "voice", "providers", "projects", "source-control", "worktrees", "browser", "scheduled-tasks", "devices", "environments", "sharing", "vault", "plugins", "meetings"] {
                        workspace.update(cx, |ws, cx| ws.native_settings_scene(Some(page), cx));
                        window.draw(cx).clear(cx);
                        window.draw(cx).clear(cx);
                        window
                            .render_to_image()
                            .expect("render a settings page")
                            .save(directory.join(format!("settings-{page}.png")))
                            .expect("save a settings page");
                    }
                    workspace.update(cx, |ws, cx| ws.native_keyboard_scene(false, cx));
                    window.draw(cx).clear(cx);
                    crate::motion::set_reduced_motion(true, cx);
                    let original = workspace.read(cx).active_view.clone();
                    let mode = workspace.update(cx, |ws, _| {
                        ws.native_task_layout(bruhs_models::TaskViewMode::List)
                    });
                    for (name, view) in [
                        ("tasks", bruhs_models::AppView::Tasks),
                        ("tasks-board", bruhs_models::AppView::Tasks),
                        ("task-card", bruhs_models::AppView::Tasks),
                        ("task-moved", bruhs_models::AppView::Tasks),
                        ("agenda-find", bruhs_models::AppView::Calendar),
                        ("agenda-plan", bruhs_models::AppView::Calendar),
                        ("task-detail", bruhs_models::AppView::Tasks),
                        ("task-calendar", bruhs_models::AppView::Tasks),
                        ("task-delete", bruhs_models::AppView::Tasks),
                        ("agenda-calendar", bruhs_models::AppView::Calendar),
                        ("agenda-meetings", bruhs_models::AppView::Meetings),
                    ] {
                        workspace.update(cx, |ws, cx| {
                            ws.active_view = view;
                            match name {
                                "tasks-board" => {
                                    ws.native_task_layout(bruhs_models::TaskViewMode::Board);
                                }
                                "task-card" => ws.native_task_card(),
                                "agenda-plan" => ws.native_day_plan(true, window, cx),
                                "task-moved" => {
                                    ws.native_task_move(bruhs_models::WorkItemStatus::InProgress)
                                }
                                "task-detail" => ws.native_task_detail(window, cx),
                                "task-calendar" => ws.native_task_calendar(window, cx),
                                "task-delete" => ws.native_task_delete(true, window, cx),
                                _ => {}
                            }
                            cx.notify();
                        });
                        window.draw(cx).clear(cx);
                        window
                            .render_to_image()
                            .expect("render destination")
                            .save(directory.join(format!("{name}.png")))
                            .expect("save destination");
                        if name == "task-delete" {
                            workspace.update(cx, |ws, cx| ws.native_task_delete(false, window, cx));
                        } else if name == "agenda-plan" {
                            workspace.update(cx, |ws, cx| ws.native_day_plan(false, window, cx));
                        }
                    }
                    workspace.update(cx, |ws, cx| {
                        ws.active_view = original;
                        ws.native_task_layout(mode);
                        cx.notify();
                    });
                    window.draw(cx).clear(cx);
                    workspace.update(cx, |ws, cx| ws.native_details_scene(true, window, cx));
                    window.draw(cx).clear(cx);
                    workspace
                        .read(cx)
                        .verify_native_action(action, &initial, cx);
                    window
                        .render_to_image()
                        .expect("render thread details")
                        .save(directory.join("thread-details.png"))
                        .expect("save thread details");
                    workspace.update(cx, |ws, cx| ws.native_details_scene(false, window, cx));
                    window.draw(cx).clear(cx);
                    workspace.update(cx, |ws, cx| ws.native_toggle_panel(window, cx));
                    for scene in ["panel-launcher", "panel-tasks"] {
                        if scene == "panel-tasks" {
                            workspace.update(cx, |ws, cx| ws.native_open_tasks(window, cx));
                        }
                        window.draw(cx).clear(cx);
                        window
                            .render_to_image()
                            .expect("render panel")
                            .save(directory.join(format!("{scene}.png")))
                            .expect("save panel");
                    }
                    drag_reference_panel(run, window, cx);
                    return;
                }
                if done {
                    finish(run, window, cx);
                } else {
                    reference(run, window, cx);
                }
            })
            .expect("reference window");
    });
}

fn prepare(run: SharedRun, window: &mut Window, cx: &mut App) {
    let (workspace, action) = {
        let state = run.borrow();
        (
            state.workspace.clone(),
            NativeAction::ALL[state.action_index],
        )
    };
    workspace.update(cx, |workspace, cx| {
        workspace.prepare_native_action(action, window, cx)
    });
    after_two_frames(window, move |_, cx| {
        let handle = run.borrow().window;
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2))
                .await;
            handle
                .update(cx, |_, window, cx| start_sample(run, window, cx))
                .expect("native fixture window");
        })
        .detach();
    });
}

fn start_sample(run: SharedRun, window: &mut Window, cx: &mut App) {
    let (workspace, action, cpu) = {
        let mut state = run.borrow_mut();
        if let Some(collector) = &mut state.collector {
            collector.collect_unseen();
        }
        (
            state.workspace.clone(),
            NativeAction::ALL[state.action_index],
            state.config.cpu,
        )
    };
    assert!(
        window.is_window_active(),
        "Native fixture must stay active during measured input"
    );
    let epoch = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("epoch")
            .as_nanos(),
    )
    .expect("epoch nanoseconds");
    let started = Instant::now();
    let cpu_start = cpu.then(CpuClock::read);
    workspace.update(cx, |workspace, cx| {
        workspace.dispatch_native_action(action, window, cx)
    });
    let dispatch_ms = started.elapsed().as_secs_f64() * 1_000.0;
    after_two_frames(window, move |window, cx| {
        let finished = Instant::now();
        let cpu_end = cpu.then(CpuClock::read);
        let (initial, workspace, iteration, warmups, window_id) = {
            let state = run.borrow();
            (
                state.initial.clone(),
                state.workspace.clone(),
                state.iteration,
                state.config.warmups,
                state.window.window_id(),
            )
        };
        assert!(window.is_window_active());
        let validation = workspace
            .read(cx)
            .verify_native_action(action, &initial, cx);
        let mut sample = json!({"iteration":iteration,"warmup":iteration<warmups,"unix_start_ns":epoch,
            "dispatch_ms":dispatch_ms,"handler_to_following_callback_ms":finished.duration_since(started).as_secs_f64()*1_000.0,
            "validation":validation,"viewport_width":f64::from(f32::from(window.viewport_size().width)),"viewport_height":f64::from(f32::from(window.viewport_size().height)),"scale_factor":f64::from(window.scale_factor())});
        if let (Some(before), Some(after)) = (cpu_start, cpu_end) {
            sample["cpu"] = after.since(&before);
        }
        {
            let mut state = run.borrow_mut();
            if let Some(collector) = &mut state.collector {
                let frames = collector
                    .collect_unseen()
                    .into_iter()
                    .filter_map(|event| match event {
                        gpui::profiler::FrameEvent::Draw(frame) => Some(frame),
                        gpui::profiler::FrameEvent::Present(_) => None,
                    })
                    .filter(|f| {
                        f.window_id == window_id
                            && f.draw_start >= started
                            && f.draw_end <= finished
                    })
                    .collect::<Vec<_>>();
                assert!(
                    !frames.is_empty(),
                    "A native draw must complete between input and the final callback"
                );
                sample["frames"] = json!(frames.iter().map(|f|json!({"draw_ms":f.draw_duration().as_secs_f64()*1_000.0,
                    "input_to_draw_end_ms":f.draw_end.duration_since(started).as_secs_f64()*1_000.0,"invalidations":f.invalidations})).collect::<Vec<_>>());
            }
            state
                .rows
                .entry(action.label().into())
                .or_default()
                .push(sample);
            state.iteration += 1;
            if state.iteration == state.config.samples + state.config.warmups {
                println!(
                    "NATIVE_ACTION_COMPLETE {}",
                    json!({"action":action.label(),"samples":state.config.samples,"warmups":state.config.warmups})
                );
                state.iteration = 0;
                state.action_index += 1;
            }
        }
        if run.borrow().action_index == NativeAction::ALL.len() {
            finish(run, window, cx);
        } else {
            prepare(run, window, cx);
        }
    });
}

fn finish(run: SharedRun, window: &mut Window, cx: &mut App) {
    let (workspace, handle, began) = {
        let s = run.borrow();
        (s.workspace.clone(), s.window, s.began)
    };
    if !workspace.read(cx).native_save_settled() {
        assert!(
            began.elapsed() < Duration::from_secs(300),
            "Native fixture save did not settle"
        );
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
            handle
                .update(cx, |_, window, cx| finish(run, window, cx))
                .expect("native save window");
        })
        .detach();
        return;
    }
    let state = run.borrow();
    let final_snapshot = workspace.read(cx).native_snapshot(cx);
    let path = state.config.directory.join("desktop-state.json");
    let disk: Value = serde_json::from_slice(&fs::read(&path).expect("temporary saved state"))
        .expect("saved fixture JSON");
    assert_eq!(
        disk, final_snapshot,
        "final temporary save must equal the complete native snapshot"
    );
    let mode = cx.global::<FixtureMode>();
    let blocked = Service::ALL.map(|service| mode.blocked[service.index()].get());
    assert!(blocked[0] >= u64::try_from(state.config.threads).expect("thread count"));
    assert!(blocked[1..].iter().all(|&count| count > 0));
    let result = if state.config.visual {
        json!({"threads":state.config.threads,"rows":state.rows})
    } else {
        json!({"threads":state.config.threads,"samples":state.config.samples,"warmups":state.config.warmups,
        "family":if state.config.cpu {"cpu"} else {"wall"},"rows":state.rows,"blocked_services":{"auth":blocked[0],"meetings":blocked[1],"preview_scan":blocked[2],"update_poll":blocked[3]},
        "final_snapshot_sha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&final_snapshot).expect("snapshot bytes"))),
        "scope":"Normal native GPUI platform,embedded Monaspace fonts,actual Workspace/Root,temporary persistence,in-memory credentials/connections. Synthetic input/action dispatch through the following native frame callback after an intervening draw/present opportunity. CPU family additionally enables frame tracing/counters. No OS input dispatch or physical presentation timing;GPU work and save acknowledgement are not included as separate accepted latency boundaries."})
    };
    // Native shutdown may terminate the process without returning from Application::run.
    if state.config.visual {
        println!("NATIVE_VISUAL_RESULT {result}");
    } else {
        println!("NATIVE_PERFORMANCE_RESULT {result}");
    }
    *state.completion.borrow_mut() = Some(Ok(result));
    window.remove_window();
    cx.quit();
}

pub(super) fn prepare_input(config: &Config) -> Result<(), String> {
    let path = config.directory.join("desktop-state.json");
    let bytes = native_fixture::saved_bytes(
        config.threads,
        "/synthetic/native-performance",
        config.conversation,
    )
    .map_err(|e| e.to_string())?;
    use std::io::Write as _;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    if config.keep_input {
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(config.directory.join("input.json"))
            .and_then(|mut copy| copy.write_all(&bytes))
            .map_err(|e| e.to_string())?;
    }
    std::env::set_var("BRUHS_DESKTOP_STATE_FILE", &path);
    // The fixture never addresses the user's local server or daemon, even if a
    // future view attempts a request outside the disabled startup paths.
    std::env::set_var("BRUHS_SERVER_URL", "http://127.0.0.1:0");
    std::env::set_var("BRUHS_CAPTURE_URL", "http://127.0.0.1:0");
    std::env::set_var(
        "BRUHS_CAPTURE_TOKEN_FILE",
        config.directory.join("no-capture-token"),
    );
    if std::env::var_os("BRUHS_DESKTOP_SMOKE_PROMPT").is_some() {
        return Err("Clear the real-provider smoke prompt before native fixtures".into());
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        std::process::exit(101)
    }));
    println!(
        "NATIVE_FIXTURE_INPUT {}",
        json!({"input_bytes":bytes.len(),"input_sha256":format!("{:x}",Sha256::digest(&bytes)),"cfg_test":cfg!(test),"binary":option_env!("CARGO_BIN_NAME"),"threads":config.threads})
    );
    Ok(())
}

pub(super) fn initialize(config: &Config, cx: &mut App) {
    bruhs_ui::init(cx);
    crate::motion::init(cx);
    cx.text_system()
        .add_fonts(assets::embedded_fonts())
        .expect("embedded native fonts");
    let names = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .filter(|n| n.starts_with("Monaspace"))
        .collect::<Vec<_>>();
    assert!(
        !names.is_empty(),
        "The native text backend must expose embedded Monaspace families"
    );
    bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
    theme::apply_bruhs_theme(cx);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("bruhs-native-fixture")
        .build()
        .expect("fixture runtime");
    let calendar = bruhs_core::google_calendar::GoogleCalendarHandle::new(
        None,
        bruhs_core::google_calendar::tokens::TokenStore::in_memory(),
        bruhs_core::google_calendar::cursor::CalendarFiles::at(config.directory.join("calendar")),
    );
    let app = bruhs_core::AppState::builder()
        .thread_waits(true)
        .secret_store(bruhs_core::secrets::SecretStore::in_memory())
        .connections(bruhs_core::connections::Connections::in_memory())
        .google_calendar(Arc::new(calendar))
        .build();
    cx.set_global(DesktopState {
        app: Arc::new(app),
        runtime: Arc::new(runtime),
    });
    cx.set_global(FixtureMode::default());
    gpui::profiler::set_trace_enabled(config.cpu);
    println!(
        "NATIVE_PLATFORM_READY {}",
        json!({"font_families":names,"frame_trace":config.cpu,"scope":if config.visual { "Synthetic scene capture with GPUI test support" } else { "Native platform;GPUI test-support absence is verified from linked Cargo artifacts before launch." }})
    );
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if args.first().is_some_and(|arg| arg == "--startup-auth") {
        return super::startup_auth::run(&args[1..]);
    }
    let config = Config::parse(args)?;
    if config.visual && (config.cpu || config.warmups != 0 || config.samples != 1) {
        return Err(
            "Visual references require a single sample, no warmups and no CPU timing".into(),
        );
    }
    prepare_input(&config)?;
    let completed = Rc::new(RefCell::new(None));
    let completion = completed.clone();
    gpui_platform::application()
        .with_assets(assets::DesktopAssets)
        .run(move |cx| {
            initialize(&config, cx);
            let captured = Rc::new(RefCell::new(None));
            let capture = captured.clone();
            let canceled = completion.clone();
            cx.activate(true);
            let handle = cx
                .open_window(
                    WindowOptions {
                        titlebar: Some(bruhs_ui::TitleBar::title_bar_options()),
                        window_min_size: Some(size(px(640.0), px(480.0))),
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(if config.inline { 1720. } else { 1280. }), px(900.0)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    |window, cx| {
                        window.set_window_title(
                            "bruhs - Native performance fixture (temporary data)",
                        );
                        window.on_window_should_close(cx, move |_, cx| {
                            if canceled.borrow().is_none() {
                                *canceled.borrow_mut() = Some(Err(
                                    "Native fixture window closed before completion".into(),
                                ));
                            }
                            cx.quit();
                            true
                        });
                        let workspace = cx.new(|cx| Workspace::new(window, cx));
                        *capture.borrow_mut() = Some(workspace.clone());
                        cx.new(|cx| Root::new(workspace, window, cx))
                    },
                )
                .expect("native fixture window");
            let workspace = captured.borrow_mut().take().expect("native workspace");
            let initial = workspace.read(cx).native_snapshot(cx);
            let state = Rc::new(RefCell::new(Run {
                collector: config.cpu.then(gpui::profiler::FrameTimingCollector::new),
                config,
                workspace,
                window: handle,
                initial,
                action_index: 0,
                iteration: 0,
                rows: BTreeMap::new(),
                completion,
                began: Instant::now(),
            }));
            AnyWindowHandle::from(handle)
                .update(cx, |_, window, cx| {
                    #[cfg(feature = "visual-reference")]
                    if state.borrow().config.conversation {
                        return conversation(state, window, cx, 0);
                    }
                    #[cfg(feature = "visual-reference")]
                    if state.borrow().config.visual {
                        return reference(state, window, cx);
                    }
                    prepare(state, window, cx)
                })
                .expect("prepare native fixture");
        });
    completed
        .borrow_mut()
        .take()
        .ok_or("Native application ended without a completed fixture")??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Config;

    fn args(directory: &std::path::Path) -> Vec<String> {
        vec![
            "--fixture-dir".into(),
            directory.to_str().expect("fixture path").into(),
            "--threads".into(),
            "1".into(),
        ]
    }

    #[test]
    fn refuses_an_existing_directory_containing_state() {
        let temporary = bruhs_os::temp::Builder::new()
            .prefix("bruhs-native-perf-")
            .tempdir()
            .expect("fixture directory");
        std::fs::write(temporary.path().join("desktop-state.json"), b"existing")
            .expect("fixture file");
        assert!(
            matches!(Config::parse(&args(temporary.path())), Err(error) if error.contains("must be empty"))
        );
    }

    #[test]
    fn refuses_directories_outside_the_dedicated_temporary_namespace() {
        let temporary = bruhs_os::temp::Builder::new()
            .prefix("other-fixture-")
            .tempdir()
            .expect("fixture directory");
        assert!(
            matches!(Config::parse(&args(temporary.path())), Err(error) if error.contains("bruhs-native-perf-*"))
        );
    }

    #[test]
    fn refuses_an_unbounded_sample_count() {
        let temporary = bruhs_os::temp::Builder::new()
            .prefix("bruhs-native-perf-")
            .tempdir()
            .expect("fixture directory");
        let mut args = args(temporary.path());
        args.extend(["--samples".into(), "101".into()]);
        assert!(matches!(Config::parse(&args), Err(error) if error.contains("supported bounds")));
    }
}
