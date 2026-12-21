use super::Form;
use crate::companion::{
    paired,
    tasks::{Action, Edit},
};
use bruhs_models::{
    agent::PermissionMode,
    coordination::{Isolation, NewTask},
    mobile::tasks::Task,
};
use peel::{App, Context, Input, Session, View};

struct Harness {
    form: Form,
    enabled: bool,
    submitted: Option<Result<NewTask, &'static str>>,
    cancelled: bool,
}

impl App for Harness {
    type Action = Action;
    fn view(&self) -> View<Action> {
        self.form.view(self.enabled)
    }
    fn update(&mut self, event: Action, _: &mut Context<Action>) {
        match event {
            Action::Connection(paired::Event::Tasks(Edit::Field(field))) => self.form.edit(field),
            Action::Connection(paired::Event::Tasks(Edit::Create)) => {
                self.submitted = Some(self.form.task())
            }
            Action::Connection(paired::Event::Tasks(Edit::Back)) => self.cancelled = true,
            _ => panic!("unexpected form command"),
        }
    }
}

fn page(first: Option<&Task>, enabled: bool) -> Session<Harness> {
    Session::with_scroll_areas(
        Harness {
            form: Form::new(first),
            enabled,
            submitted: None,
            cancelled: false,
        },
        320.,
        300.,
    )
}

#[test]
fn compact_form_defaults_to_an_isolated_task_and_explicit_submission() {
    let mut ui = page(None, true);
    assert!(
        ui.input("task-title", Input::Edit("  Improve search  ".into())),
        "missing new task title"
    );
    assert!(ui.input("task-path", Input::Edit("  /work/host  ".into())));
    assert!(ui.input(
        "task-prompt",
        Input::Edit("  Add search.\nTest it.  ".into())
    ));
    assert!(ui.model().submitted.is_none());
    assert!(ui.input("task-create", Input::Activate));
    assert_eq!(
        ui.model().submitted,
        Some(Ok(NewTask {
            title: "Improve search".into(),
            project_path: "/work/host".into(),
            model: "codex/default".into(),
            prompt: "Add search.\nTest it.".into(),
            effort: None,
            execution_timeout_seconds: None,
            permission_mode: PermissionMode::Default,
            isolation: Isolation::Worktree {
                base_branch: "main".into()
            },
            spec_id: None
        }))
    );
}

#[test]
fn reuse_only_the_host_project_and_model_and_preserve_the_explicit_folder_choice() {
    let first: Task = serde_json::from_value(serde_json::json!({
        "id":"recent","project_path":"/host/project","working_path":"/host/temp-checkout",
        "title":"Old task","model":"provider/small","permission_mode":"bypassPermissions",
        "state":"ready","messages":[],"live_output":"","approvals":[]
    }))
    .unwrap();
    let mut ui = page(Some(&first), true);
    assert!(ui.model().form.title.is_empty());
    assert!(ui.model().form.prompt.is_empty());
    assert!(ui.input("task-title", Input::Edit("Next".into())));
    assert!(ui.input("task-prompt", Input::Edit("Check it.".into())));
    let task = ui.model().form.task().unwrap();
    assert_eq!(task.project_path, first.project_path);
    assert_eq!(task.model, first.model);
    assert_eq!(task.permission_mode, PermissionMode::Default);
    assert!(matches!(task.isolation, Isolation::Worktree { .. }));
    assert!(ui.input("task-base", Input::Edit("  develop  ".into())));
    assert!(ui.input("task-model", Input::Edit("  new/model ".into())));
    assert!(ui.input("task-shared", Input::Activate));
    assert!(ui.node("task-folder-warning").is_some());
    assert!(ui.node("task-base").is_none());
    assert_eq!(ui.model().form.task().unwrap().isolation, Isolation::Shared);
    assert!(ui.input("task-worktree", Input::Activate));
    assert!(ui.node("task-folder-warning").is_none());
    let task = ui.model().form.task().unwrap();
    assert_eq!(
        task.isolation,
        Isolation::Worktree {
            base_branch: "develop".into()
        }
    );
    assert_eq!(task.model, "new/model");
    assert!(ui.input("task-cancel", Input::Activate));
    assert!(ui.model().cancelled);
    assert!(ui.model().submitted.is_none());
}

#[test]
fn empty_fields_and_an_isolated_blank_base_are_rejected_before_submission() {
    let mut ui = page(None, true);
    let fields = [
        ("task-title", "Title"),
        ("task-path", "D:\\Work"),
        ("task-model", "custom"),
        ("task-prompt", "Do it"),
    ];
    for (key, text) in fields {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    for (key, text) in fields {
        assert!(ui.input(key, Input::Edit(" \t ".into())));
        assert_eq!(
            ui.model().form.task().unwrap_err(),
            "Enter a title, host path, model and instructions."
        );
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    assert!(ui.input("task-base", Input::Edit("  ".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert_eq!(
        ui.model().submitted,
        Some(Err("Enter a base branch for the new worktree."))
    );
    assert!(ui.input("task-shared", Input::Activate));
    assert_eq!(ui.model().form.task().unwrap().isolation, Isolation::Shared);
    assert!(ui.input("task-worktree", Input::Activate));
    assert!(ui.model().form.task().is_err());
}

#[test]
fn permission_modes_are_single_choice_and_keyboard_navigation_does_not_select() {
    let mut ui = page(None, true);
    assert!(ui.input("task-ask", Input::Down));
    assert_eq!(ui.take_focus(), Some("task-edits"));
    assert_eq!(ui.model().form.permission, PermissionMode::Default);
    for (key, mode) in [
        ("task-plan", PermissionMode::Plan),
        ("task-edits", PermissionMode::AcceptEdits),
        ("task-full", PermissionMode::BypassPermissions),
        ("task-ask", PermissionMode::Default),
    ] {
        assert!(ui.input(key, Input::Activate));
        assert_eq!(ui.model().form.permission, mode);
        let peel::Control::Button {
            style: Some(style), ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected an accessible choice")
        };
        assert!(style
            .accessibility_label
            .as_deref()
            .unwrap()
            .ends_with("radio button, selected"));
    }
    assert!(ui.model().submitted.is_none());
}

#[test]
fn disabled_form_blocks_edits_and_create_but_allows_local_cancel() {
    let mut ui = page(None, false);
    for key in [
        "task-title",
        "task-model",
        "task-path",
        "task-prompt",
        "task-base",
    ] {
        assert!(!ui.input(key, Input::Edit("ignored".into())));
    }
    for key in ["task-full", "task-shared", "task-create"] {
        assert!(!ui.input(key, Input::Activate));
    }
    assert!(ui.input("task-cancel", Input::Activate));
    assert!(ui.model().cancelled);
    assert!(ui.model().submitted.is_none());
}

#[test]
fn compact_layout_scrolls_fields_at_full_touch_size_and_retains_editor_identity() {
    let mut ui = page(None, true);
    let id = |ui: &Session<Harness>| {
        let peel::Control::Editor { document_id, .. } = &ui.node("task-prompt").unwrap().control
        else {
            panic!("expected multiline instructions")
        };
        *document_id
    };
    let document = id(&ui);
    for (width, height) in [(320., 252.), (390., 760.), (844., 300.)] {
        ui.resize(width, height);
        let [area] = ui.scroll_areas() else {
            panic!("expected one scrollable form")
        };
        assert_eq!(area.key, "task-form");
        assert!(area.content_height > area.viewport.height);
        for node in ui.nodes() {
            if !matches!(node.control, peel::Control::Label { .. }) {
                assert!(node.bounds.height >= 44., "{} too small", node.key);
            }
            if let Some(key) = node.scroll {
                assert_eq!(key, area.key);
                assert!(node.bounds.x + node.bounds.width <= area.viewport.width);
                assert!(node.bounds.y + node.bounds.height <= area.content_height);
            }
        }
        for key in ["task-create", "task-cancel"] {
            let node = ui.node(key).unwrap();
            assert!(node.scroll.is_none());
            assert!(node.bounds.y >= area.viewport.y + area.viewport.height);
            assert!(node.bounds.y + node.bounds.height <= height);
        }
        assert_eq!(document, id(&ui));
    }
    assert_ne!(document, id(&page(None, true)));
}

#[test]
fn task_creation_choices_expose_the_selected_permission_and_folder() {
    let mut ui = page(None, true);
    for (default, alternative) in [("task-ask", "task-plan"), ("task-worktree", "task-shared")] {
        let selected = |ui: &Session<Harness>, key| ui.node(key).unwrap().control.toggled();
        assert_eq!(
            selected(&ui, default),
            Some(true),
            "task defaults lacked a selected accessibility state"
        );
        assert_eq!(selected(&ui, alternative), Some(false));
        assert!(ui.input(alternative, Input::Activate));
        assert_eq!(selected(&ui, default), Some(false));
        assert_eq!(selected(&ui, alternative), Some(true));
    }
    assert!(ui.model().submitted.is_none());
}
