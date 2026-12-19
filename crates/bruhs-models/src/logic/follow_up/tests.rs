use super::*;

#[test]
fn idle_send_and_running_queue() {
    assert_eq!(
        composer_action(false, false, false, false, false, FollowUp::default()),
        ComposerAction::Send
    );
    assert_eq!(
        composer_action(true, false, false, false, true, FollowUp::default()),
        ComposerAction::Queue
    );
    assert_eq!(
        composer_action(true, true, false, false, true, FollowUp::default()),
        ComposerAction::Interrupt
    );
    assert_eq!(
        composer_action(true, false, true, false, true, FollowUp::default()),
        ComposerAction::SteerUnavailable
    );
    assert_eq!(
        composer_action(true, true, true, false, true, FollowUp::default()),
        ComposerAction::Interrupt
    );
}

#[test]
fn held_queue_resumes_from_an_empty_composer() {
    assert_eq!(
        composer_action(false, true, false, true, true, FollowUp::default()),
        ComposerAction::Resume
    );
    assert_eq!(
        composer_action(false, false, false, true, true, FollowUp::default()),
        ComposerAction::Send
    );
    assert_eq!(
        composer_action(false, true, false, true, false, FollowUp::default()),
        ComposerAction::Send
    );
}

#[test]
fn stored_steer_is_queue_unless_the_provider_can_steer() {
    assert_eq!(effective_follow_up("steer", false), "queue");
    assert_eq!(effective_follow_up("steer", true), "steer");
    assert_eq!(effective_follow_up("queue", true), "queue");
    assert_eq!(effective_follow_up("", true), "queue");
    assert!(provider_can_steer(AgentProvider::Claude));
    assert!(!provider_can_steer(AgentProvider::Codex));
}

#[test]
fn claude_steer_flips_with_the_opposite_key() {
    let steer = FollowUp {
        wants_steer: true,
        can_steer: true,
    };
    let queue = FollowUp {
        wants_steer: false,
        can_steer: true,
    };
    assert_eq!(
        composer_action(true, false, false, false, false, steer),
        ComposerAction::Steer
    );
    assert_eq!(
        composer_action(true, false, true, false, false, steer),
        ComposerAction::Queue
    );
    assert_eq!(
        composer_action(true, false, true, false, false, queue),
        ComposerAction::Steer
    );
    assert!(action_enabled_for(ComposerAction::Steer, false));
    assert!(!action_enabled_for(ComposerAction::Steer, true));
}

#[test]
fn lost_edit_keeps_text_only_when_the_prior_draft_was_empty() {
    assert_eq!(composer_after_lost_edit("", "edited"), "edited");
    assert_eq!(composer_after_lost_edit("old draft", "edited"), "old draft");
}

#[test]
fn steer_and_empty_send_are_the_disabled_actions() {
    assert!(!action_enabled_for(ComposerAction::SteerUnavailable, false));
    assert!(!action_enabled_for(ComposerAction::Send, true));
    assert!(action_enabled_for(ComposerAction::Queue, false));
    assert!(action_enabled_for(ComposerAction::Interrupt, true));
    assert!(action_enabled_for(ComposerAction::Resume, true));
}
