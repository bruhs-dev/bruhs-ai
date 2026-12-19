use super::*;

#[test]
fn bug_report_url_encodes_version_and_platform_as_the_only_parameters() {
    assert_eq!(
        bug_report_url("1.2.3+beta", "web"),
        "https://report.bruhs.dev/bruhs-ai?version=1.2.3%2Bbeta&platform=web"
    );
}

#[test]
fn links_name_threads_and_views_by_their_web_routes() {
    assert_eq!(
        parse_app_link(&thread_link("t-1")),
        Some(AppLink::Thread("t-1".into()))
    );
    assert_eq!(
        parse_app_link(" bruhs://thread/t-1/ "),
        Some(AppLink::Thread("t-1".into()))
    );
    let view = AppView::ConversationDetail {
        conversation_id: "c-1".into(),
    };
    assert_eq!(view_link(&view), "bruhs://open/inbox/c-1");
    assert_eq!(parse_app_link(&view_link(&view)), Some(AppLink::View(view)));
    assert_eq!(
        parse_app_link("bruhs://open/workbench"),
        Some(AppLink::View(AppView::Workbench))
    );
    for unknown in [
        "bruhs://thread/",
        "bruhs://open",
        "bruhs://openinbox",
        "bruhs://open/nowhere",
        "https://bruhs.ai/#/inbox",
    ] {
        assert_eq!(parse_app_link(unknown), None, "{unknown}");
    }
}

#[test]
fn prompt_link_needs_visible_content_beside_presentation_selectors() {
    for url in [
        "bruhs://new?prompt=%EF%B8%8F",
        "https://bruhs.ai/prompt#thread/notes?prompt=%EF%B8%8E",
        "bruhs://new?pr=example%2Fpaper%237&prompt=%EF%B8%8F",
    ] {
        assert_eq!(
            parse_prompt_link(url),
            Err(PromptLinkError::HiddenOnly),
            "presentation selector opened a blank draft"
        );
    }
}

#[test]
fn draft_links_round_trip_punctuation_newlines_and_emoji() {
    let text = "First & second? #42\n👩‍💻 + 50%";
    let link = new_prompt_link(text).unwrap();
    assert_eq!(
        parse_prompt_link(&link),
        Ok(Some(PromptLink {
            destination: PromptDestination::New {
                repository: None,
                model: None
            },
            prompt: Some(LinkedPrompt {
                text: text.into(),
                removed_hidden_characters: false,
            }),
        }))
    );
}

#[test]
fn hosted_prompt_is_an_exact_origin_fragment_link() {
    let link = hosted_prompt_link("Café & review?").unwrap();
    assert_eq!(
        link,
        "https://bruhs.ai/prompt#/new?prompt=Caf%C3%A9+%26+review%3F"
    );
    assert_eq!(
        parse_prompt_link(&link),
        parse_prompt_link("bruhs://new?prompt=Caf%C3%A9+%26+review%3F")
    );
    assert_eq!(
        parse_prompt_link("https://other.example/prompt#/new?prompt=x"),
        Ok(None)
    );
}

#[test]
fn contextual_share_round_trips_the_repository_and_model_without_local_paths() {
    let repo = PromptRepository::from_remote_identity("remote:github.com/Example/Docs").unwrap();
    let link = hosted_prompt_link_with_context(
        "Review & refine",
        PromptShareContext {
            repository: &repo,
            provider: crate::agent::AgentProvider::Codex,
            model: "gpt-5.4",
        },
    )
    .unwrap();
    assert!(link.starts_with("https://bruhs.ai/prompt#/new?prompt="));
    let link = parse_prompt_link(&link).unwrap().unwrap();
    assert_eq!(
        link.destination,
        PromptDestination::New {
            repository: Some(repo),
            model: Some(PromptModel {
                provider: Some("codex".into()),
                id: Some("gpt-5.4".into())
            })
        }
    );
    assert_eq!(link.prompt.unwrap().text, "Review & refine");
}

#[test]
fn draft_links_remove_hidden_text_and_ignore_execution_options() {
    assert_eq!(
            parse_prompt_link("bruhs://thread/t-1/?prompt=Read%0D%0Afirst%E2%80%8B&permission=full&branch=other#fragment"),
            Ok(Some(PromptLink {
                destination: PromptDestination::Thread("t-1".into()),
                prompt: Some(LinkedPrompt {
                    text: "Read\nfirst".into(),
                    removed_hidden_characters: true,
                }),
            }))
        );
    assert_eq!(parse_prompt_link("bruhs://thread/t-1"), Ok(None));
    assert_eq!(parse_prompt_link("bruhs://open/inbox?prompt=x"), Ok(None));
}

#[test]
fn repository_and_model_preferences_remain_separate_from_draft_text() {
    let link = parse_prompt_link("bruhs://new?prompt=Review&repo=https%3A%2F%2Fgithub.com%2FExample%2Fapp.git&provider=CLAUDE&model=claude-sonnet-4-6&permission=bypass").unwrap().unwrap();
    let PromptDestination::New {
        repository: Some(repository),
        model: Some(model),
    } = link.destination
    else {
        panic!("expected a project and model")
    };
    assert_eq!(link.prompt.unwrap().text, "Review");
    assert_eq!(repository.slug(), "Example/app");
    assert!(repository.matches_remote("remote:github.com/example/APP"));
    assert!(!repository.matches_remote("remote:github.com.example/example/APP"));
    assert!(!repository.matches_remote("remote:github.com/example/APP/another"));
    assert_eq!(model.provider.as_deref(), Some("claude"));
    assert_eq!(model.id.as_deref(), Some("claude-sonnet-4-6"));
}

#[test]
fn pull_requests_take_precedence_and_can_open_without_a_draft() {
    let link = parse_prompt_link(
        "https://bruhs.ai/prompt#/new?pr=Example%2Fapp%2342&repo=other%2Fapp&provider=codex",
    )
    .unwrap()
    .unwrap();
    let PromptDestination::PullRequest(pr) = link.destination else {
        panic!("expected a pull request")
    };
    assert_eq!(pr.url(), "https://github.com/Example/app/pull/42");
    assert_eq!(link.prompt, None);
    for invalid in [
        "Example/app/0",
        "Example/app/9007199254740992",
        "https://github.com.example/Example/app/pull/42",
        "https://github.com/Example/app/issues/42",
    ] {
        assert!(PromptPullRequest::parse(invalid).is_none(), "{invalid}");
    }
    assert_eq!(
        parse_prompt_link("bruhs://new?prompt=review&repo=a%2Fx&repo=b%2Fx"),
        Err(PromptLinkError::DuplicateTarget)
    );
}

#[test]
fn draft_links_reject_empty_oversize_hidden_and_ambiguous_payloads() {
    for (link, error) in [
        ("bruhs://new?prompt=+", PromptLinkError::Missing),
        ("bruhs://new?prompt=%E2%80%8D", PromptLinkError::HiddenOnly),
        (
            "bruhs://new?prompt=one&prompt=two",
            PromptLinkError::Duplicate,
        ),
    ] {
        assert_eq!(parse_prompt_link(link), Err(error));
    }
    assert!(new_prompt_link(&"😃".repeat(MAX_LINKED_PROMPT_CHARS)).is_ok());
    assert_eq!(
        new_prompt_link(&"a".repeat(MAX_LINKED_PROMPT_CHARS + 1)),
        Err(PromptLinkError::TooLong)
    );
}
