use super::super::{AppView, Workspace};
use super::{APP_LINK_THREAD_MISSING, APP_LINK_UNKNOWN};
use crate::{app_state::DesktopState, theme};
use gpui::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let entity = Rc::new(RefCell::new(None));
    let captured = entity.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = entity.borrow().clone().expect("workspace");
    (workspace, cx)
}

fn notice(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .meetings_hub
            .read(cx)
            .notice
            .as_ref()
            .map(|notice| notice.message.clone())
    })
}

#[gpui::test]
fn missing_repository_waits_for_a_destination_choice(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let before = workspace.threads.len();
        let link =
            super::parse_prompt_link("bruhs://new?repo=example%2Fdemo&prompt=Review%20this%20diff")
                .unwrap()
                .unwrap();
        workspace.finish_prompt_resolution(link, None, &[], window, cx);
        assert_eq!(workspace.threads.len(), before);
        assert_eq!(workspace.top_layer, Some(super::TopLayer::PromptTarget));
        workspace.use_prompt_without_project(window, cx);
        assert_eq!(workspace.threads.len(), before + 1);
        let thread = workspace.active_thread().unwrap();
        assert!(thread.project_name.is_empty());
        assert_eq!(
            thread.chat.read(cx).prompt_link_text(cx),
            "Review this diff"
        );
        assert!(thread.chat.read(cx).messages.is_empty());
    });
}

#[gpui::test]
fn pull_link_reuses_the_known_thread_for_that_repository(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let project = super::DesktopProjectLocation {
            path: "/example/demo".into(),
            name: "demo".into(),
        };
        workspace.new_thread_in_project(project.name.clone(), project.path.clone(), window, cx);
        let thread = workspace.threads.last_mut().unwrap();
        let id = thread.id.clone();
        let branch = "bruhs/pr-42-test".to_owned();
        thread.branch = Some(branch.clone());
        workspace.known_thread_pulls.insert(
            id.clone(),
            super::pull_settlement::Observation::linked(project.path.clone(), branch, 42),
        );
        workspace.new_general_thread(window, cx);
        let count = workspace.threads.len();
        let link = super::parse_prompt_link("bruhs://new?pr=example%2Fdemo%2342")
            .unwrap()
            .unwrap();
        let matches = [project.path.clone()];
        workspace.finish_prompt_resolution(link, Some(project), &matches, window, cx);
        assert_eq!(workspace.active_thread_id.as_deref(), Some(id.as_str()));
        assert_eq!(workspace.threads.len(), count);
        assert!(workspace.prompt_link_choice.is_none());
    });
}

#[gpui::test]
fn links_open_views_and_threads_like_their_web_routes(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_app_link("bruhs://open/inbox", window, cx);
        assert_eq!(workspace.active_view, AppView::Inbox);
        workspace.open_app_link("bruhs://open/workbench", window, cx);
        assert_eq!(workspace.active_view, AppView::Workbench);
        let id = workspace.threads[0].id.clone();
        workspace.open_app_link(&format!("bruhs://thread/{id}"), window, cx);
        assert_eq!(workspace.active_view, AppView::Chat);
        assert_eq!(workspace.active_thread_id.as_deref(), Some(id.as_str()));
        workspace.open_app_link("bruhs://thread/not-here", window, cx);
    });
    assert_eq!(
        notice(&workspace, cx).as_deref(),
        Some(APP_LINK_THREAD_MISSING)
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_app_link("bruhs://open/nowhere", window, cx);
    });
    assert_eq!(notice(&workspace, cx).as_deref(), Some(APP_LINK_UNKNOWN));
}

#[gpui::test]
fn a_prompt_link_is_a_fresh_draft_and_keeps_the_existing_thread(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_general_thread(window, cx);
        let existing = workspace.active_thread().unwrap().chat.clone();
        existing.update(cx, |chat, cx| {
            chat.set_composer_draft("My original draft".into(), window, cx);
        });
        let before = workspace.threads.len();
        workspace.open_app_link(
            "bruhs://new?prompt=%2Fclear&permission=full&branch=other",
            window,
            cx,
        );
        assert_eq!(workspace.threads.len(), before + 1);
        let target = workspace.active_thread().unwrap();
        assert!(target.project_name.is_empty());
        let chat = target.chat.read(cx);
        assert_eq!(chat.prompt_link_text(cx).as_ref(), "/clear");
        assert_eq!(chat.permission_mode, workspace.permission_mode);
        assert!(chat.messages.is_empty());
        assert_eq!(
            existing.read(cx).prompt_link_text(cx).as_ref(),
            "My original draft"
        );
    });
}

#[gpui::test]
fn a_thread_prompt_link_waits_for_the_existing_draft_choice(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let (id, chat) = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_general_thread(window, cx);
        let thread = workspace.active_thread().unwrap();
        let id = thread.id.clone();
        let chat = thread.chat.clone();
        chat.update(cx, |chat, cx| {
            chat.set_composer_draft("Original draft".into(), window, cx);
        });
        workspace.new_general_thread(window, cx);
        (id, chat)
    });
    let link = format!("bruhs://thread/{id}?prompt=Review%E2%80%8B+this");
    let open = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.open_app_link(&link, window, cx);
            assert_eq!(workspace.active_thread_id.as_deref(), Some(id.as_str()));
        });
        cx.run_until_parked();
    };
    open(cx);
    let keep = cx.debug_bounds("desktop-linked-prompt-dismiss").unwrap();
    cx.simulate_click(keep.center(), Modifiers::default());
    cx.run_until_parked();
    chat.read_with(cx, |chat, cx| {
        assert_eq!(chat.prompt_link_text(cx).as_ref(), "Original draft");
    });
    assert!(cx.debug_bounds("desktop-linked-prompt-banner").is_none());

    open(cx);
    let replace = cx.debug_bounds("desktop-linked-prompt-replace").unwrap();
    cx.simulate_click(replace.center(), Modifiers::default());
    cx.run_until_parked();
    chat.read_with(cx, |chat, cx| {
        assert_eq!(chat.prompt_link_text(cx).as_ref(), "Review this");
        assert!(chat.messages.is_empty());
    });
    assert!(cx.debug_bounds("desktop-linked-prompt-banner").is_some());
    assert!(cx.debug_bounds("desktop-linked-prompt-replace").is_none());
}

#[gpui::test]
fn the_palette_copies_a_portable_prompt_draft(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_general_thread(window, cx);
        workspace
            .active_thread()
            .unwrap()
            .chat
            .update(cx, |chat, cx| {
                chat.set_composer_draft("Review café & planning".into(), window, cx);
            });
        assert!(workspace
            .filtered_command_actions(cx)
            .iter()
            .any(|action| action.id == "copy-prompt-link"));
        workspace.execute_command_action("copy-prompt-link", window, cx);
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(copied.starts_with("https://bruhs.ai/prompt#/new?prompt="));
        let draft = super::parse_prompt_link(&copied).unwrap().unwrap();
        assert_eq!(
            draft.destination,
            super::PromptDestination::New {
                repository: None,
                model: None
            }
        );
        assert_eq!(draft.prompt.unwrap().text, "Review café & planning");
    });
}

#[gpui::test]
async fn the_palette_adds_context_only_when_the_user_chooses_it(cx: &mut TestAppContext) {
    let directory = bruhs_os::temp::tempdir().unwrap();
    for args in [
        &["init", "-q"][..],
        &["remote", "add", "origin", "git@github.com:Example/Docs.git"],
    ] {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(directory.path())
            .status()
            .unwrap()
            .success());
    }
    let (workspace, cx) = workspace(cx);
    let project = super::DesktopProjectLocation {
        path: directory.path().to_str().unwrap().into(),
        name: "Review workspace".into(),
    };
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project(project.name.clone(), project.path.clone(), window, cx);
        workspace.remember_project(project.clone(), cx);
        workspace
            .active_thread()
            .unwrap()
            .chat
            .update(cx, |chat, cx| {
                chat.set_model("gpt-5.4", cx);
                chat.set_composer_draft("Review the release notes.".into(), window, cx);
            });
    });
    cx.condition(&workspace, |workspace, _| {
        workspace.project_prompt_repository(&project.path).is_some()
    })
    .await;
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace
            .filtered_command_actions(cx)
            .iter()
            .any(|action| action.id == "copy-prompt-link-with-context"));
        workspace.execute_command_action("copy-prompt-link-with-context", window, cx);
        let link = cx.read_from_clipboard().unwrap().text().unwrap();
        let parsed = super::parse_prompt_link(&link).unwrap().unwrap();
        let super::PromptDestination::New {
            repository: Some(repository),
            model: Some(model),
        } = parsed.destination
        else {
            panic!("expected share context")
        };
        assert_eq!(repository.slug(), "Example/Docs");
        assert_eq!(model.provider.as_deref(), Some("codex"));
        assert_eq!(model.id.as_deref(), Some("gpt-5.4"));
        assert_eq!(parsed.prompt.unwrap().text, "Review the release notes.");
        assert!(!link.contains(directory.path().to_str().unwrap()));
    });
}
