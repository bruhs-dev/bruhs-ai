use super::super::{
    ContinueInWorkbench, FocusCommandBar, JumpThread, OpenProjectInEditor, UndoSidebar,
};
use super::{binding_names, rules_from_saved};
use crate::views::chat::StashDraft;
use crate::views::diff_panel::FindInDiff;
use ::core::prelude::v1::test;
use bruhs_models::logic::keybindings::{default_keybindings, gpui_shortcut};
use gpui::Action;

#[test]
fn every_default_command_is_bound_or_handled_by_the_interceptor() {
    for rule in default_keybindings() {
        let names = binding_names(&rule.command);
        if rule.command == "thread.undo"
            || matches!(
                rule.command.as_str(),
                "workspace.focusNext" | "workspace.focusPrevious"
            )
            || crate::views::usage::UsageShortcut::from_command(&rule.command).is_some()
            || super::CalendarShortcut::from_command(&rule.command).is_some()
        {
            assert!(names.is_empty());
        } else {
            assert!(!names.is_empty(), "{}", rule.command);
        }
        if rule.key.is_empty() {
            assert!(
                bruhs_models::logic::keybindings::UNBOUND_BY_DEFAULT
                    .contains(&rule.command.as_str()),
                "{}",
                rule.command
            );
            assert!(gpui_shortcut(&rule.key).is_none());
            continue;
        }
        let shortcut = gpui_shortcut(&rule.key).unwrap_or_else(|| panic!("{}", rule.key));
        assert!(super::parses(&shortcut), "{shortcut} from {}", rule.key);
    }
}

#[test]
fn empty_storage_loads_the_defaults() {
    assert_eq!(
        rules_from_saved(Vec::new(), 0).len(),
        default_keybindings().len()
    );
}

#[test]
fn binding_names_match_the_action_types() {
    assert_eq!(
        <FocusCommandBar as Action>::name(&FocusCommandBar),
        "workspace::FocusCommandBar"
    );
    assert_eq!(
        <JumpThread as Action>::name(&JumpThread(0)),
        "workspace::JumpThread"
    );
    assert_eq!(
        <StashDraft as Action>::name(&StashDraft),
        "chat::StashDraft"
    );
    assert_eq!(
        <FindInDiff as Action>::name(&FindInDiff),
        "diff_panel::FindInDiff"
    );
    assert_eq!(
        <OpenProjectInEditor as Action>::name(&OpenProjectInEditor),
        binding_names("project.openInEditor")[0]
    );
    assert_eq!(
        <UndoSidebar as Action>::name(&UndoSidebar),
        "workspace::UndoSidebar"
    );
    assert_eq!(
        <ContinueInWorkbench as Action>::name(&ContinueInWorkbench),
        binding_names("thread.continueInWorkbench")[0]
    );
}
