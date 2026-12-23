#[cfg(target_os = "macos")]
#[path = "appkit/align.rs"]
mod align;
#[path = "appkit/api.rs"]
mod api;
#[cfg(target_os = "macos")]
#[path = "appkit/appearance.rs"]
mod appearance;
#[cfg(target_os = "macos")]
#[path = "appkit/automations.rs"]
mod automations;
#[cfg(target_os = "macos")]
#[path = "appkit/background_tasks.rs"]
mod background_tasks;
#[cfg(target_os = "macos")]
#[path = "appkit/backup.rs"]
mod backup;
#[cfg(target_os = "macos")]
#[path = "support/boards.rs"]
mod board_fixture;
#[cfg(target_os = "macos")]
#[path = "appkit/board_library.rs"]
mod board_library;
#[cfg(target_os = "macos")]
#[path = "appkit/boards.rs"]
mod boards;
#[path = "appkit/branch.rs"]
mod branch;
#[cfg(target_os = "macos")]
#[path = "appkit/calendar_card.rs"]
mod calendar_card;
#[cfg(target_os = "macos")]
#[path = "appkit/calendar_conflict.rs"]
mod calendar_conflict;
#[cfg(target_os = "macos")]
#[path = "appkit/calendar_sources.rs"]
mod calendar_sources;
#[cfg(target_os = "macos")]
#[path = "appkit/capture.rs"]
mod capture;
#[cfg(target_os = "macos")]
#[path = "support/chat.rs"]
mod chat;
#[cfg(target_os = "macos")]
#[path = "appkit/chrome.rs"]
mod chrome;
#[cfg(target_os = "macos")]
#[path = "appkit/code.rs"]
mod code;
#[cfg(target_os = "macos")]
#[path = "appkit/composer.rs"]
mod composer;
#[cfg(target_os = "macos")]
#[path = "appkit/composer_files.rs"]
mod composer_files;
#[cfg(target_os = "macos")]
#[path = "appkit/creation.rs"]
mod creation;
#[cfg(target_os = "macos")]
#[path = "appkit/crew.rs"]
mod crew;
#[cfg(target_os = "macos")]
#[path = "appkit/database.rs"]
mod database;
#[cfg(target_os = "macos")]
#[path = "appkit/devices.rs"]
mod devices;
#[cfg(target_os = "macos")]
#[path = "appkit/diagnostics.rs"]
mod diagnostics;
#[cfg(target_os = "macos")]
#[path = "appkit/dock.rs"]
mod dock;
#[cfg(target_os = "macos")]
#[path = "appkit/embedded.rs"]
mod embedded;
#[cfg(target_os = "macos")]
#[path = "appkit/environments.rs"]
mod environments;
#[cfg(target_os = "macos")]
#[path = "appkit/fields.rs"]
mod fields;
#[cfg(target_os = "macos")]
#[path = "appkit/file_browser.rs"]
mod file_browser;
#[cfg(target_os = "macos")]
#[path = "appkit/find_thread.rs"]
mod find_thread;
#[cfg(target_os = "macos")]
#[path = "appkit/folders.rs"]
mod folders;
#[cfg(target_os = "macos")]
#[path = "appkit/inbox_split.rs"]
mod inbox_split;
#[cfg(target_os = "macos")]
#[path = "appkit/knowledge.rs"]
mod knowledge;
#[cfg(target_os = "macos")]
#[path = "appkit/launcher.rs"]
mod launcher;
#[cfg(target_os = "macos")]
#[path = "appkit/library.rs"]
mod library;
#[cfg(target_os = "macos")]
#[path = "appkit/limits.rs"]
mod limits;
#[cfg(target_os = "macos")]
#[path = "appkit/local_inbox.rs"]
mod local_inbox;
#[cfg(target_os = "macos")]
#[path = "appkit/maintenance.rs"]
mod maintenance;
#[cfg(target_os = "macos")]
#[path = "appkit/media.rs"]
mod media;
#[cfg(target_os = "macos")]
#[path = "appkit/meeting_speakers.rs"]
mod meeting_speakers;
#[cfg(target_os = "macos")]
#[path = "appkit/meetings.rs"]
mod meetings;
#[cfg(target_os = "macos")]
#[path = "appkit/mentions.rs"]
mod mentions;
#[cfg(target_os = "macos")]
#[path = "appkit/move_in.rs"]
mod move_in;
#[cfg(target_os = "macos")]
#[path = "appkit/native.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "appkit/notes.rs"]
mod notes;
#[cfg(target_os = "macos")]
#[path = "appkit/notifications.rs"]
mod notifications;
#[cfg(target_os = "macos")]
#[path = "appkit/people.rs"]
mod people;
#[path = "appkit/picker.rs"]
mod picker;
#[cfg(target_os = "macos")]
#[path = "appkit/plugins.rs"]
mod plugins;
#[cfg(target_os = "macos")]
#[path = "appkit/prediction.rs"]
mod prediction;
#[cfg(target_os = "macos")]
#[path = "appkit/preview.rs"]
mod preview;
#[cfg(target_os = "macos")]
#[path = "appkit/project_settings.rs"]
mod project_settings;
#[cfg(target_os = "macos")]
#[path = "appkit/provider_setup.rs"]
mod provider_setup;
#[cfg(target_os = "macos")]
#[path = "appkit/question.rs"]
mod question;
#[cfg(target_os = "macos")]
#[path = "appkit/reader.rs"]
mod reader;
#[cfg(target_os = "macos")]
#[path = "appkit/recovery.rs"]
mod recovery;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/reference.rs"]
mod reference;
#[cfg(target_os = "macos")]
#[path = "appkit/rename.rs"]
mod rename;
#[cfg(target_os = "macos")]
#[path = "appkit/role.rs"]
mod role;
#[cfg(target_os = "macos")]
#[path = "appkit/row_actions.rs"]
mod row_actions;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/runtimes.rs"]
mod runtimes;
#[cfg(target_os = "macos")]
#[path = "appkit/scrollbars.rs"]
mod scrollbars;
#[cfg(target_os = "macos")]
#[path = "appkit/search_details.rs"]
mod search_details;
#[cfg(target_os = "macos")]
#[path = "appkit/secret.rs"]
mod secret;
#[cfg(target_os = "macos")]
#[path = "appkit/semantics.rs"]
mod semantics;
#[cfg(target_os = "macos")]
#[path = "appkit/sharing.rs"]
mod sharing;
#[cfg(target_os = "macos")]
#[path = "appkit/shelves.rs"]
mod shelves;
#[cfg(target_os = "macos")]
#[path = "appkit/shortcuts.rs"]
mod shortcuts;
#[cfg(target_os = "macos")]
#[path = "appkit/steering.rs"]
mod steering;
#[cfg(target_os = "macos")]
#[path = "appkit/task_details.rs"]
mod task_details;
#[cfg(target_os = "macos")]
#[path = "appkit/task_planning.rs"]
mod task_planning;
#[cfg(target_os = "macos")]
#[path = "appkit/task_scroll.rs"]
mod task_scroll;
#[cfg(target_os = "macos")]
#[path = "appkit/terminal_workspace.rs"]
mod terminal_workspace;
#[cfg(target_os = "macos")]
#[path = "appkit/thread_import.rs"]
mod thread_import;
#[cfg(target_os = "macos")]
#[path = "appkit/transcript.rs"]
mod transcript;
#[cfg(target_os = "macos")]
#[path = "appkit/trust.rs"]
mod trust;
#[cfg(target_os = "macos")]
#[path = "appkit/turn_diff.rs"]
mod turn_diff;
#[cfg(target_os = "macos")]
#[path = "appkit/turns.rs"]
mod turns;
#[cfg(target_os = "macos")]
#[path = "appkit/vault.rs"]
mod vault;
#[cfg(target_os = "macos")]
#[path = "appkit/voice.rs"]
mod voice;
#[cfg(target_os = "macos")]
#[path = "appkit/widgets.rs"]
mod widgets;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/workbench.rs"]
mod workbench;
#[cfg(target_os = "macos")]
#[path = "appkit/workspace.rs"]
mod workspace;
#[cfg(target_os = "macos")]
#[path = "appkit/zoom.rs"]
mod zoom;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The AppKit checks require macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(option) = args.next() {
        use reader::Scene;
        match option.to_str() {
            #[cfg(feature = "test-support")]
            Some("--reference-light" | "--reference-dark" | "--drawn-light" | "--drawn-dark") => {
                return reference::run(
                    args.next().expect("capture directory").into(),
                    option == "--reference-light" || option == "--drawn-light",
                    option == "--drawn-light" || option == "--drawn-dark",
                );
            }
            Some("--native-sidebar") => {
                let input = std::path::PathBuf::from(args.next().expect("synthetic workspace"));
                let mut count = || {
                    args.next()
                        .expect("count")
                        .to_string_lossy()
                        .parse()
                        .expect("integer")
                };
                return native::run(&input, count(), count());
            }
            Some("--mentions") => return mentions::run(args.next().map(Into::into)),
            Some("--scrollbars") => {
                return scrollbars::run(args.next().expect("capture directory").into())
            }
            Some("--commands") => {
                return mac::commands(args.next().expect("capture directory").into())
            }
            Some("--chrome") => {
                return chrome::run(
                    args.next().expect("capture directory").into(),
                    args.next().is_some_and(|s| s == "--fullscreen"),
                )
            }
            Some("--fields") => return fields::run(args.next().expect("capture directory").into()),
            Some("--prediction") => {
                return prediction::run(args.next().expect("capture directory").into())
            }
            Some("--maintenance") => {
                return maintenance::run(args.next().expect("capture directory").into())
            }
            Some("--notifications") => {
                return notifications::run(args.next().expect("capture directory").into())
            }
            Some("--terminal-workspace") => {
                return terminal_workspace::run(args.next().expect("capture directory").into())
            }
            Some("--usage-limits") => {
                return limits::run(args.next().expect("capture directory").into())
            }
            Some("--diagnostics") => {
                return diagnostics::run(args.next().expect("capture directory").into())
            }
            Some("--shortcuts") => {
                return shortcuts::run(args.next().expect("capture directory").into())
            }
            Some("--zoom") => return zoom::run(args.next().expect("capture directory").into()),
            Some("--appearance") => {
                return appearance::run(args.next().expect("capture directory").into())
            }
            Some("--vault") => return vault::run(args.next().expect("capture directory").into()),
            Some("--environments") => {
                return environments::run(args.next().expect("capture directory").into())
            }
            Some("--backup") => return backup::run(args.next().expect("capture directory").into()),
            Some("--meeting-dock") => {
                return meetings::run(args.next().expect("capture directory").into(), true)
            }
            Some("--meetings") => {
                return meetings::run(args.next().expect("capture directory").into(), false)
            }
            Some("--move-in") => {
                return move_in::run(args.next().expect("capture directory").into())
            }
            Some("--thread-import") => {
                return thread_import::run(args.next().expect("capture directory").into())
            }
            Some("--calendar-card") => {
                return calendar_card::run(args.next().expect("capture directory").into())
            }
            Some("--search-details") => {
                return search_details::run(args.next().expect("capture directory").into())
            }
            Some("--calendar-conflict") => {
                return calendar_conflict::run(
                    args.next().expect("capture directory").into(),
                    args.next()
                        .expect("review action")
                        .into_string()
                        .expect("action"),
                )
            }
            Some("--calendar-sources") => {
                return calendar_sources::run(args.next().expect("capture directory").into())
            }
            Some("--local-inbox") => {
                return local_inbox::run(args.next().expect("capture directory").into())
            }
            Some("--capture") => {
                return capture::run(args.next().expect("capture directory").into())
            }
            Some("--workbench") => {
                return embedded::run(args.next().expect("capture directory").into())
            }
            Some("--api") => return api::run(args.next().expect("capture directory").into()),
            Some("--meeting-speakers") => {
                return meeting_speakers::run(args.next().expect("capture directory").into())
            }
            Some("--notes") => return notes::run(args.next().expect("capture directory").into()),
            Some("--people") => return people::run(args.next().expect("capture directory").into()),
            Some("--plugins") => {
                return plugins::run(args.next().expect("capture directory").into())
            }
            Some("--transcript") => {
                return transcript::run(
                    args.next().expect("capture directory").into(),
                    args.next().expect("case").to_string_lossy().into_owned(),
                )
            }
            Some("--composer-files") => {
                return composer_files::run(
                    args.next().expect("capture directory").into(),
                    args.next().expect("case").to_string_lossy().into_owned(),
                )
            }
            Some("--workspace") => {
                return workspace::run(
                    args.next().expect("capture directory").into(),
                    args.next().expect("case").to_string_lossy().into_owned(),
                )
            }
            Some("--devices") => {
                return devices::run(args.next().expect("capture directory").into())
            }
            Some("--database") => {
                return database::run(args.next().expect("capture directory").into())
            }
            Some("--project-settings") => {
                return project_settings::run(args.next().expect("capture directory").into())
            }
            Some("--provider-setup") => {
                return provider_setup::run(args.next().expect("capture directory").into())
            }
            Some("--crew") => return crew::run(args.next().expect("capture directory").into()),
            Some("--automations") => {
                return automations::run(args.next().expect("capture directory").into())
            }
            Some("--creation") => {
                return creation::run(args.next().expect("capture directory").into())
            }
            Some("--dock") => return dock::run(args.next().map(Into::into)),
            Some("--task-details") => {
                return task_details::run(args.next().expect("capture directory").into())
            }
            Some("--task-return") => return task_planning::returning::run(args),
            Some("--task-planning") => {
                return task_planning::run(args.next().expect("capture directory").into())
            }
            Some("--task-scroll") => {
                return task_scroll::run(args.next().expect("capture directory").into())
            }
            Some("--board-proposals" | "--board-reject") => {
                return board_library::proposals::run(
                    args.next().expect("capture directory").into(),
                    option == "--board-reject",
                )
            }
            Some("--board-library") => {
                return board_library::run(args.next().expect("capture directory").into())
            }
            Some("--boards") => return boards::run(),
            Some("--preview") => return preview::run(true),
            Some("--preview-window") => return preview::run(false),
            Some("--meeting-history") => return library::run(library::Probe::Meetings),
            Some("--knowledge") => {
                return knowledge::run(args.next().expect("capture directory").into())
            }
            Some("--library") => return library::run(library::Probe::Read),
            Some("--library-write") => return library::run(library::Probe::Write),
            Some("--licenses") => return library::run(library::Probe::Licenses),
            Some("--life-ledger") => return library::run(library::Probe::Ledger),
            Some("--life-write") => return library::run(library::Probe::Life),
            Some("--people-write") => return library::run(library::Probe::People),
            Some("--sharing") => return sharing::run(false),
            Some("--sharing-frontmost") => return sharing::run(true),
            Some("--inbox-split") => {
                return inbox_split::run(args.next().expect("capture directory").into())
            }
            Some("--inbox") => return dock::inbox(args.next().map(Into::into)),
            Some("--reader-choice") => return reader::choice::run(args.next().map(Into::into)),
            Some("--reader") => return reader::run(false, Scene::Standard),
            Some("--follow") => return reader::run(true, Scene::Standard),
            Some("--reader-inline") => return reader::run(false, Scene::Inline),
            Some("--follow-inline") => return reader::run(true, Scene::Inline),
            Some("--reader-edit") => return reader::run(false, Scene::Edit),
            Some("--follow-edit") => return reader::run(true, Scene::Edit),
            #[cfg(feature = "test-support")]
            Some("--reader-wrap") => return reader::wrap::run(),
            _ => {}
        }
        if option == "--folders" {
            return folders::run();
        }
        if option == "--folder-child" {
            return folders::child(args.next().expect("private home").into());
        }
        if option == "--snooze-wake" {
            return mac::timed_wake();
        }
        if option == "--row-actions" {
            return row_actions::run();
        }
        if option == "--shelves" {
            let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
            let workspace = std::path::PathBuf::from(args.next().expect("desktop workspace"));
            return shelves::run(directory, &workspace);
        }
        if option == "--thread-find" {
            return find_thread::run(args.next().expect("output directory").into());
        }
        if option == "--queue" {
            return mac::queue(args.next().map(Into::into));
        }
        if option == "--recover" {
            return recovery::run();
        }
        if option == "--recover-child" {
            return recovery::child(
                args.next().expect("test directory").into(),
                args.next().expect("step").into_string().expect("step name"),
            );
        }
        if option == "--question" {
            return question::run(args.next().map(Into::into));
        }
        if option == "--turn" {
            return turns::run(
                args.next().expect("capture directory").into(),
                args.next()
                    .expect("turn state")
                    .into_string()
                    .expect("state name"),
            );
        }
        if option == "--secret" || option == "--secret-compact" {
            return secret::run(
                args.next().expect("capture directory").into(),
                option == "--secret-compact",
            );
        }
        if option == "--branch" {
            return branch::run(args.next().expect("capture directory").into());
        }
        if option == "--role" {
            return role::run(args.next().expect("capture directory").into());
        }
        if option == "--widgets" || option == "--widgets-fullscreen" {
            return widgets::run(args.next().expect("capture directory").into());
        }
        if option == "--media" || option == "--attachments" {
            return media::run(
                args.next().expect("capture directory").into(),
                option == "--attachments",
            );
        }
        if option == "--rename" {
            return rename::run(args.next().expect("capture directory").into());
        }
        if option == "--file-browser" {
            return file_browser::run(args.next().expect("capture directory").into());
        }
        if option == "--launcher" {
            return launcher::run(args.next().expect("capture directory").into());
        }
        if option == "--background-tasks" {
            return background_tasks::run(args.next().expect("capture directory").into());
        }
        if option == "--steering" {
            return steering::run(args.next().expect("capture directory").into());
        }
        if option == "--picker" {
            return picker::run(args.next().expect("capture directory").into());
        }
        if option == "--composer" {
            return composer::run(args.next().expect("capture directory").into());
        }
        if option == "--trust" {
            return trust::run(args.next().expect("capture directory").into());
        }
        if option == "--permission" {
            return mac::permission(args.next().map(Into::into));
        }
        if option == "--setup-runtime" {
            return mac::runtime_setup(args.next().expect("capture directory").into());
        }
        let setup = match option.to_str() {
            Some("--setup") => Some(mac::Setup::Project),
            Some("--files") => Some(mac::Setup::Files),
            Some("--capture-general") => Some(mac::Setup::General),
            Some("--capture-inline") => Some(mac::Setup::Inline),
            Some("--capture-conversation") => Some(mac::Setup::Conversation),
            _ => None,
        };
        if let Some(mode) = setup {
            return mac::setup(
                mode,
                args.next().map(Into::into),
                args.next().map(Into::into),
            );
        }
        if option == "--turn-diff" || option == "--capture-review" {
            return turn_diff::run(option == "--capture-review");
        }
        if option == "--panel" {
            return mac::panel();
        }
        if option == "--terminal" {
            return mac::terminal();
        }
        if option == "--chat" {
            return mac::chat();
        }
        if option == "--save-on-quit" {
            let dir = bruhs_os::temp::tempdir()?;
            let copy = dir.path().join("copy.json");
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg("--quit-child")
                .arg(&copy)
                .status()?;
            assert!(status.success(), "AppKit close failed");
            let data: serde_json::Value = serde_json::from_slice(&std::fs::read(&copy)?)?;
            let prompts = data["saved_prompts"]
                .as_array()
                .expect("saved prompt array");
            assert_eq!(prompts.len(), 2);
            assert_eq!(prompts[0]["text"], "second 🍊");
            assert_eq!(prompts[1]["text"], "first");
            let threads = data["threads"].as_array().expect("saved threads");
            let mut recent = threads.iter().rev();
            let child = recent.next().expect("side chat")["id"]
                .as_str()
                .expect("side chat ID");
            let parent = recent.next().expect("new chat")["id"]
                .as_str()
                .expect("parent ID");
            assert_ne!(child, parent);
            assert_eq!(data["active_thread_id"], child);
            assert_eq!(data["thread_origins"][child]["side_chat"], parent);
            assert!(data["thread_origins"].get(parent).is_none());
            bruhs_peel::open_snapshot(&copy)?;
            println!("AppKit quit saved two prompts, a new chat and its linked side chat");
            return Ok(());
        }
        if option == "--quit-child" {
            let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
            let copy = std::path::PathBuf::from(args.next().expect("new workspace path"));
            let model = bruhs_peel::open_workspace_copy(&fixture, &copy)?;
            dispatch2::DispatchQueue::main().exec_async(|| {
                if std::panic::catch_unwind(mac::quit_during_save).is_err() {
                    std::process::exit(1);
                }
            });
            return peel::run("Peel checks", 1280, 740, model);
        }
        if option == "--activity" {
            let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
            let model = bruhs_peel::open_snapshot(&fixture)?;
            dispatch2::DispatchQueue::main().exec_async(|| {
                if std::panic::catch_unwind(mac::activity).is_err() {
                    std::process::exit(1);
                }
                println!("AppKit activity, project picker and saved prompts passed");
                std::process::exit(0);
            });
            return peel::run("Peel checks", 1280, 740, model);
        }
        if option == "--scroll" {
            return scroll::run();
        }
        if option == "--stream" {
            return stream::run();
        }
        assert_eq!(option, "--capture");
        let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
        let height = args
            .next()
            .expect("expected viewport height")
            .to_str()
            .expect("UTF-8 height")
            .parse()
            .expect("valid height");
        mac::schedule_driver(true, move || {
            let result = std::panic::catch_unwind(|| mac::capture(&directory));
            std::process::exit(i32::from(result.is_err()));
        });
        let snapshot = std::path::PathBuf::from(args.next().expect("desktop workspace"));
        #[cfg(feature = "test-support")]
        let model = bruhs_peel::open_snapshot_with_runtimes(
            &snapshot,
            voice::Microphones,
            runtimes::Fixture::default(),
            workbench::Fixture,
            code::Fixture,
        )?;
        #[cfg(not(feature = "test-support"))]
        let model = bruhs_peel::open_snapshot_with_voice(&snapshot, voice::Microphones)?;
        return peel::run("Peel checks", 1280, height, model);
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        if std::panic::catch_unwind(mac::check).is_err() {
            std::process::exit(1);
        }
        println!(
            "AppKit sidebar, font, text selection, composition, Markdown and undo checks passed"
        );
        std::process::exit(0);
    });
    peel::run("Peel checks", 1280, 640, bruhs_peel::sidebar())
}

#[cfg(target_os = "macos")]
#[path = "appkit/scroll.rs"]
mod scroll;

#[cfg(target_os = "macos")]
#[path = "appkit/stream.rs"]
mod stream;

#[cfg(target_os = "macos")]
#[path = "appkit/mac"]
mod mac {
    mod activity;
    mod capture;
    mod checks;
    mod panel;
    mod queue;
    mod runtime_setup;
    mod setup;

    pub use activity::{activity, chat, permission, quit_during_save};
    pub use capture::capture;
    pub use checks::check;
    pub(super) use panel::{commands, drag_panel};
    pub use panel::{panel, terminal};
    pub use queue::{queue, timed_wake};
    pub use runtime_setup::runtime_setup;
    pub use setup::{setup, Setup};

    use objc2::{rc::Retained, sel};
    use objc2_app_kit::*;
    use objc2_foundation::{MainThreadMarker, NSRange, NSString};

    pub(super) fn control(window: &NSWindow, key: &str) -> Retained<NSView> {
        find_control(window, key).unwrap_or_else(|| panic!("missing control {key}"))
    }

    pub(super) fn find_control(window: &NSWindow, key: &str) -> Option<Retained<NSView>> {
        let content = window.contentView().expect("window content");
        let layer = content
            .subviews()
            .to_vec()
            .into_iter()
            .find(|view| {
                NSAccessibility::accessibilityIdentifier(&**view)
                    .is_some_and(|id| id.to_string() == "peel-dialog")
            })
            .unwrap_or(content);
        fn search(view: Retained<NSView>, key: &str) -> Option<Retained<NSView>> {
            if NSAccessibility::accessibilityIdentifier(&*view)
                .is_some_and(|id| id.to_string() == key)
            {
                return Some(view);
            }
            if let Some(scroll) = view.downcast_ref::<NSScrollView>() {
                return search(scroll.documentView()?, key);
            }
            view.subviews()
                .to_vec()
                .into_iter()
                .find_map(|child| search(child, key))
        }
        search(layer, key)
    }

    pub(super) fn drawn_button(view: &NSView) -> Retained<NSAccessibilityElement> {
        assert!(!view.isAccessibilityElement());
        let children = view.accessibilityChildren().expect("surface children");
        assert_eq!(children.len(), 1);
        let element = children
            .objectAtIndex(0)
            .downcast::<NSAccessibilityElement>()
            .expect("drawn button");
        assert_eq!(
            element.accessibilityIdentifier(),
            NSAccessibility::accessibilityIdentifier(view)
        );
        element
    }

    pub(super) fn press(window: &NSWindow, key: &str) {
        let view = control(window, key);
        let Some(button) = view.downcast_ref::<NSButton>() else {
            let element = drawn_button(&view);
            assert_eq!(
                element.isAccessibilityEnabled(),
                element.accessibilityPerformPress(),
                "activation {key}"
            );
            return;
        };
        // SAFETY: The sender is optional and this button belongs to our test window.
        unsafe { button.performClick(None) };
    }

    pub(super) fn press_text(window: &NSWindow, key: &str, suffix: &str) {
        let view = control(window, key);
        let button = view
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|child| child.downcast::<NSButton>().ok())
            .find(|button| {
                NSAccessibility::accessibilityLabel(&**button)
                    .is_some_and(|label| label.to_string().ends_with(suffix))
            })
            .unwrap_or_else(|| panic!("missing text press {suffix} in {key}"));
        assert!(!button.isHidden(), "text press {suffix} is laid out");
        // SAFETY: The sender is optional and this button belongs to our test window.
        unsafe { button.performClick(None) };
    }

    pub(super) fn draft(window: &NSWindow) -> Retained<NSTextView> {
        control(window, "draft")
            .downcast::<NSTextView>()
            .expect("draft text view")
    }

    fn focus_draft(window: &NSWindow) -> Retained<NSTextView> {
        let view = draft(window);
        assert!(window.makeFirstResponder(Some(&view)));
        view
    }

    pub(super) fn schedule_driver(capture: bool, run: impl FnOnce() + Send + 'static) {
        use dispatch2::{DispatchQueue, DispatchTime};
        use std::time::{Duration, Instant};

        fn wait_for_key_window(deadline: Instant, run: impl FnOnce() + Send + 'static) {
            let mtm = MainThreadMarker::new().expect("AppKit main thread");
            let app = NSApplication::sharedApplication(mtm);
            let ready = if background() {
                app.windows()
                    .iter()
                    .any(|w| w.title().to_string() == "Peel checks" && w.isKeyWindow())
            } else {
                app.keyWindow()
                    .is_some_and(|w| w.title().to_string() == "Peel checks")
            };
            if ready {
                run();
            } else if Instant::now() >= deadline {
                eprintln!("Peel checks did not become the key window within five seconds");
                std::process::exit(1);
            } else {
                let next = DispatchTime::try_from(Duration::from_millis(16)).expect("retry time");
                DispatchQueue::main()
                    .after(next, move || wait_for_key_window(deadline, run))
                    .expect("schedule window check");
            }
        }

        if capture && background() {
            peel::assume_key_window(true);
        }
        DispatchQueue::main().exec_async(move || {
            if capture {
                wait_for_key_window(Instant::now() + Duration::from_secs(5), run);
            } else {
                run();
            }
        });
    }

    pub(super) fn background() -> bool {
        std::env::var_os("PEEL_CAPTURE_BACKGROUND").is_some_and(|v| v == "1")
    }

    pub(super) fn test_window() -> Retained<NSWindow> {
        let mtm = MainThreadMarker::new().expect("AppKit main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.windows()
            .to_vec()
            .into_iter()
            .find(|w| w.title().to_string() == "Peel checks")
            .expect("Peel test window")
    }

    pub(super) fn enter(window: &NSWindow) {
        return_key(window, NSEventModifierFlags::empty());
    }
    fn return_key(window: &NSWindow, flags: NSEventModifierFlags) {
        send_key(window, "\r", 36, flags);
    }
    pub(super) fn send_key(window: &NSWindow, chars: &str, code: u16, flags: NSEventModifierFlags) {
        let chars = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, objc2_foundation::NSPoint::new(0., 0.), flags,
            0., window.windowNumber(), None, &chars, &chars, false, code,
        ).expect("local key event");
        window.sendEvent(&event);
    }

    pub(super) fn check_send(window: &NSWindow, enabled: bool) {
        let send = control(window, "send")
            .downcast::<NSButton>()
            .expect("send button");
        assert_eq!(send.isEnabled(), enabled);
        assert!(send.title().is_empty());
        assert_eq!(send.frame().size, objc2_foundation::NSSize::new(32., 32.));
        assert_eq!(send.image().expect("send arrow").size().width, 16.);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*send)
                .expect("send label")
                .to_string(),
            "Send message"
        );
    }

    pub(super) fn save_window(window: &NSWindow, path: &std::path::Path) {
        assert!(
            window.isKeyWindow(),
            "inactive capture of {:?}",
            path.file_name()
        );
        let view = window.contentView().expect("window content");
        save_view(&view, path);
    }

    pub(super) fn save_view(view: &NSView, path: &std::path::Path) {
        view.layoutSubtreeIfNeeded();
        view.displayIfNeeded();
        let bounds = view.bounds();
        let rep = view
            .bitmapImageRepForCachingDisplayInRect(bounds)
            .expect("bitmap");
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        // SAFETY: An empty dictionary contains no incorrectly typed properties.
        let data = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &objc2_foundation::NSDictionary::new(),
            )
        }
        .expect("PNG");
        std::fs::write(path, data.to_vec()).expect("write captured image");
    }

    pub(super) fn secondary_click(
        window: &NSWindow,
        table: &NSTableView,
        row: isize,
    ) -> Retained<NSEvent> {
        let rect = table.rectOfRow(row);
        let point = table.convertPoint_toView(
            objc2_foundation::NSPoint::new(24., rect.origin.y + 10.),
            None,
        );
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::RightMouseDown, point, NSEventModifierFlags::empty(), 0.,
            window.windowNumber(), None, 1, 1, 1.,
        ).expect("table secondary click")
    }

    fn focus_workspace(window: &NSWindow) {
        assert!(window.makeFirstResponder(None));
        assert!(
            window
                .firstResponder()
                .is_none_or(|view| view.downcast::<NSTextView>().is_err()),
            "Redraw requires workspace focus"
        );
    }

    pub(super) fn conversation(directory: std::path::PathBuf, step: usize) {
        use dispatch2::{DispatchQueue, DispatchTime};
        if step == 26 {
            focus_workspace(&test_window());
        }
        if step < 30 {
            let next =
                DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
            DispatchQueue::main()
                .after(next, move || conversation(directory, step + 1))
                .expect("schedule conversation capture");
            return;
        }
        let window = test_window();
        focus_workspace(&window);
        for key in [
            "terminal-toggle",
            "panel-toggle",
            "attach",
            "capture",
            "dictate",
        ] {
            control(&window, key);
        }
        let sign_in = control(&window, "setup-title")
            .downcast::<NSTextField>()
            .expect("account status");
        assert_eq!(sign_in.stringValue().to_string(), "Sign in to Claude Code");
        check_send(&window, false);
        super::turns::check_conversation_hover(&window);
        save_window(&window, &directory.join("conversation.png"));
        println!("AppKit conversation captured");
        stop_capture(&window);
    }

    fn stop_capture(window: &NSWindow) {
        let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined, objc2_foundation::NSPoint::new(0., 0.),
            NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 0, 0, 0,
        ).expect("wake the event loop after capture");
        NSApplication::sharedApplication(MainThreadMarker::new().expect("main")).stop(None);
        window.postEvent_atStart(&wake, true);
    }

    pub(super) fn shortcut(window: &NSWindow, chars: &str, code: u16, shift: bool) -> bool {
        let mut flags = NSEventModifierFlags::Command;
        if shift {
            flags |= NSEventModifierFlags::Shift;
        }
        let chars = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, objc2_foundation::NSPoint::new(0., 0.), flags,
            0., window.windowNumber(), None, &chars, &chars, false, code,
        ).expect("local key equivalent");
        window.performKeyEquivalent(&event)
    }
}
