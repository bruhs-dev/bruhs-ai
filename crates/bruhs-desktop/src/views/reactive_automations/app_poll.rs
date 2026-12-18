//! The App source on the desktop (D20; web `reactive_automations/app_poll.rs`
//! and the routine editors): what to watch, the account to poll with, the
//! repository and how often. A poll runs as the owner, so its accounts are
//! the owner's: Global GitHub accounts for the GitHub watches and the
//! connected mailboxes for new email. Every rule and line of copy is
//! `bruhs_models::apps`', so the web editor matches.
//!
//! Also what both editors do with a newer Bruhs' source: its type changes
//! only after the owner confirms, since that replaces what that Bruhs
//! saved, and it is never saved as it is (ruling F3).
use super::*;
use bruhs_models::apps::{
    check_poll_account, new_poll_form, open_apps_from_own_address, poll_account_choices,
    poll_account_label, poll_account_options, poll_form_for, poll_form_kind, poll_form_with_watch,
    watch_label, AppPollForm, AppQuery, AppsListing, PollWatch, APPS_LOADING, CHANGE_NEWER_SOURCE,
    CHANGE_TYPE, MINUTES_LABEL, NO_GITHUB_ACCOUNTS, NO_MAILBOXES, POLL_ACCOUNT_LABEL,
    POLL_ACCOUNT_NEEDED, REPO_HINT, REPO_LABEL, SOURCE_KIND_APP, SOURCE_KIND_OTHER,
    STARTS_WHEN_APP, WATCH_LABEL,
};
use bruhs_models::vault::KEEP;

const WATCHES: [PollWatch; 3] = [
    PollWatch::GithubIssues,
    PollWatch::GithubPulls,
    PollWatch::NewMail,
];
/// Web `bg-durian-500/10` behind the newer-source question.
const CONFIRM_FILL_OPACITY: f32 = 0.1;

fn watch_selector(watch: PollWatch) -> &'static str {
    match watch {
        PollWatch::GithubIssues => "desktop-app-poll-watch-github_issues",
        PollWatch::GithubPulls => "desktop-app-poll-watch-github_pulls",
        PollWatch::NewMail => "desktop-app-poll-watch-new_mail",
    }
}

/// The "Starts when" choices: the App source only on a service that keeps
/// one, or for a routine that already has one (shown off with the reason),
/// and a newer Bruhs' source only for a routine that has one.
pub(super) fn starts_when_options(apps: bool, current: &str) -> Vec<(&'static str, &'static str)> {
    let mut options = vec![
        ("folder", "A file arrives"),
        ("http", "A website changes"),
        ("command", "A command reports a change"),
        ("schedule", "On a repeating schedule"),
        ("calendar", "At set times of day"),
        ("once", "Once at a set time"),
        ("webhook", "A webhook arrives"),
        ("app_event", "A meeting event occurs"),
        ("custom", "A custom event arrives"),
    ];
    if apps || current == "app_poll" {
        options.push(("app_poll", STARTS_WHEN_APP));
    }
    if current == "other" {
        options.push(("other", SOURCE_KIND_OTHER));
    }
    options
}

/// The advanced editor's source types, plus the read-only type of the
/// source it has open, so the choices always show the one it has. The
/// advanced editor never builds an App source (ruling F18).
pub(super) fn source_type_options(current: &str) -> Vec<(&'static str, &'static str)> {
    let mut options = vec![
        ("folder", "Folder"),
        ("http", "Website"),
        ("command", "Command"),
        ("schedule", "Schedule"),
        ("calendar", "Calendar"),
        ("once", "Once"),
        ("webhook", "Webhook"),
        ("app_event", "App event"),
        ("custom", "Custom event"),
    ];
    match current {
        "app_poll" => options.push(("app_poll", SOURCE_KIND_APP)),
        "other" => options.push(("other", SOURCE_KIND_OTHER)),
        _ => {}
    }
    options
}

/// Whether picking `kind` must ask first: the open source is a newer
/// Bruhs' one and `kind` replaces it. Then the pick waits on Change type.
pub(super) fn ask_before_kind(source: &mut SourceEditor, kind: &'static str) -> bool {
    if source.kind == "other" && kind != "other" {
        source.change_type = Some(kind);
        return true;
    }
    source.change_type = None;
    false
}

/// The routine editor's type change: the type, and the value it starts
/// with.
pub(super) fn automation_kind(
    source: &mut SourceEditor,
    kind: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    source.kind = kind;
    source.value = edit_field(
        if kind == "app_event" {
            "meeting.completed"
        } else {
            ""
        },
        kind == "command",
        window,
        cx,
    );
    if kind == "schedule" {
        source
            .interval
            .update(cx, |input, cx| input.set_value("3600", window, cx));
    }
}

/// The App source the routine editor reviews: refused on an older service
/// (`blocked`), with a malformed form, or with an account the loaded
/// listing no longer offers.
pub(super) fn app_poll_source(
    form: &AppPollForm,
    listing: Option<&AppsListing>,
    blocked: Option<&'static str>,
) -> Result<SourceKind, String> {
    if let Some(reason) = blocked {
        return Err(reason.to_owned());
    }
    let source = poll_form_kind(form)?;
    check_poll_account(form, listing)?;
    Ok(source)
}

/// The App source's fields in a routine's editor.
pub(crate) struct AppPollEditor {
    watch: PollWatch,
    account: String,
    repo: Entity<InputState>,
    minutes: Entity<InputState>,
}

impl AppPollEditor {
    /// The fields `kind` opens with: its own when it is an App source,
    /// else new GitHub issues at the default interval.
    pub(super) fn new(kind: &SourceKind, window: &mut Window, cx: &mut App) -> Self {
        let form = poll_form_for(kind).unwrap_or_else(new_poll_form);
        let repo = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(REPO_HINT);
            input.set_value(&form.repo, window, cx);
            input
        });
        Self {
            watch: form.watch,
            account: form.account,
            repo,
            minutes: edit_input(&form.minutes, window, cx),
        }
    }

    /// The fields as typed.
    pub(super) fn form(&self, cx: &App) -> AppPollForm {
        AppPollForm {
            watch: self.watch,
            account: self.account.clone(),
            repo: value(&self.repo, cx),
            minutes: value(&self.minutes, cx),
        }
    }

    #[cfg(test)]
    pub(super) fn inputs_for_test(&self) -> (Entity<InputState>, Entity<InputState>) {
        (self.repo.clone(), self.minutes.clone())
    }
}

/// The owner's app accounts and mailboxes, for App sources: the routine
/// editor's account choices and the mailbox a new mail routine names. Read
/// when a routine's editor opens, or once when the snapshot first holds a
/// new mail routine, and never stored.
#[derive(Default)]
pub(super) struct PollApps {
    listing: Option<AppsListing>,
    /// Why the accounts can't be listed, such as an older server.
    notice: Option<String>,
    asked: bool,
    /// Bumped by each load, so an older answer never replaces a newer one.
    generation: u64,
    task: Option<Task<()>>,
    /// Every request, as `METHOD path`; tests never reach a server.
    #[cfg(test)]
    requests: Vec<String>,
}

impl PollApps {
    pub(super) fn listing(&self) -> Option<&AppsListing> {
        self.listing.as_ref()
    }
}

impl ReactiveAutomations {
    /// Read the owner's app accounts and mailboxes again.
    pub(super) fn load_poll_apps(&mut self, cx: &mut Context<'_, Self>) {
        let client = self.client.clone();
        let poll = &mut self.poll_apps;
        poll.asked = true;
        poll.generation = poll.generation.wrapping_add(1);
        let generation = poll.generation;
        #[cfg(test)]
        poll.requests.push("GET /api/apps".into());
        if cfg!(test) {
            return;
        }
        let operation = spawn_tokio(cx, async move { client.apps_listing().await });
        poll.task = Some(cx.spawn(async move |this, cx| {
            let result = operation.await;
            // The panel may be gone by now.
            let _ = this.update(cx, |this, cx| {
                this.poll_apps_answered(generation, result, cx)
            });
        }));
    }

    /// A new mail routine names its mailbox, so the first snapshot that
    /// holds one reads the listing.
    pub(super) fn note_poll_sources(&mut self, cx: &mut Context<'_, Self>) {
        let wants = !self.poll_apps.asked
            && self.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.sources.iter().any(|source| {
                    matches!(
                        source.kind,
                        SourceKind::AppPoll {
                            query: AppQuery::NewMail,
                            ..
                        }
                    )
                })
            });
        if wants {
            self.load_poll_apps(cx);
        }
    }

    fn poll_apps_answered(
        &mut self,
        generation: u64,
        result: Result<AppsListing, ServerError>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.poll_apps.generation != generation {
            return;
        }
        let (listing, notice) = match result {
            Ok(listing) => (Some(listing), None),
            Err(error) if error.is_not_found() => {
                (None, Some(ServiceNotice::ServingOld.message().to_owned()))
            }
            Err(ServerError::Status { code, .. }) if code == reqwest::StatusCode::FORBIDDEN => (
                None,
                Some(open_apps_from_own_address(self.client.base_url())),
            ),
            Err(error) => (None, Some(error.vault_message())),
        };
        self.poll_apps.task = None;
        self.poll_apps.listing = listing;
        self.poll_apps.notice = notice;
        cx.notify();
    }

    /// Why an App source can't be saved here: an older service, or one
    /// whose version isn't known yet.
    pub(super) fn app_source_block(&self) -> Option<&'static str> {
        (!self.apps_ready()).then(|| {
            self.apps_reason()
                .unwrap_or(ServiceNotice::ServingOld.message())
        })
    }

    /// The mailbox a new mail routine names, when the listing has it.
    pub(super) fn poll_label(&self, kind: &SourceKind) -> Option<String> {
        self.poll_apps
            .listing()
            .and_then(|listing| poll_account_label(kind, listing))
    }

    fn choose_poll_watch(&mut self, watch: PollWatch, cx: &mut Context<'_, Self>) {
        let listing = self.poll_apps.listing.as_ref();
        if let Some(Editor::Automation(editor)) = self.editor.as_mut() {
            let poll = editor.poll_mut();
            let next = poll_form_with_watch(&poll.form(cx), watch, listing);
            poll.watch = next.watch;
            poll.account = next.account;
        }
        cx.notify();
    }

    fn choose_poll_account(&mut self, account: String, cx: &mut Context<'_, Self>) {
        if let Some(Editor::Automation(editor)) = self.editor.as_mut() {
            editor.poll_mut().account = account;
        }
        cx.notify();
    }

    /// Change type: the newer Bruhs' source takes the type the owner
    /// picked, which replaces it once saved.
    fn confirm_type_change(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.editor.as_mut() {
            Some(Editor::Source(editor)) => {
                if let Some(kind) = editor.change_type.take() {
                    editor.kind = kind;
                }
            }
            Some(Editor::Automation(editor)) => {
                let source = editor.source_mut();
                if let Some(kind) = source.change_type.take() {
                    automation_kind(source, kind, window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// The question before a newer Bruhs' source changes type, while it
    /// waits on Change type or Keep.
    pub(super) fn render_newer_source_confirm(
        &self,
        source: &SourceEditor,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        source.change_type?;
        Some(
            div()
                .debug_selector(|| "desktop-newer-source-confirm".to_string())
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .p_3()
                .rounded(px(8.0))
                .bg(theme::durian_500().opacity(CONFIRM_FILL_OPACITY))
                .child(
                    div()
                        .id("desktop-newer-source-question")
                        .role(Role::Alert)
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(theme::durian_200())
                        .child(CHANGE_NEWER_SOURCE),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            control("desktop-newer-source-change", CHANGE_TYPE, self.busy)
                                .debug_selector(|| "desktop-newer-source-change".to_string())
                                .on_activate(cx, |this, window, cx| {
                                    this.confirm_type_change(window, cx)
                                }),
                        )
                        .child(
                            ghost_control("desktop-newer-source-keep", KEEP, self.busy)
                                .debug_selector(|| "desktop-newer-source-keep".to_string())
                                .on_activate(cx, |this, _, cx| {
                                    if let Some(source) = this.source_editor_mut() {
                                        source.change_type = None;
                                    }
                                    cx.notify();
                                }),
                        ),
                ),
        )
    }

    /// The App source's fields: Watch, Account, Repository (GitHub only)
    /// and Check every, off with the reason on an older service.
    pub(super) fn render_app_poll(&self, poll: &AppPollEditor, cx: &Context<'_, Self>) -> Div {
        let disabled = self.app_source_block();
        let off = disabled.is_some() || self.busy;
        let form = poll.form(cx);
        let listing = self.poll_apps.listing();
        let watches = div()
            .debug_selector(|| "desktop-app-poll-watch".to_string())
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(muted(WATCH_LABEL))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(WATCHES.into_iter().map(|watch| {
                        let selector = watch_selector(watch);
                        let chosen = form.watch == watch;
                        control(selector, watch_label(watch), off)
                            .debug_selector(move || selector.to_string())
                            .aria_selected(chosen)
                            .when(chosen, |button| button.bg(theme::selection()))
                            .when(!off, |button| {
                                button.on_activate(cx, move |this, _, cx| {
                                    this.choose_poll_watch(watch, cx)
                                })
                            })
                    })),
            );
        // Nothing to choose, or no list: say why.
        let status = self.poll_apps.notice.clone().or_else(|| match listing {
            None => Some(APPS_LOADING.to_owned()),
            Some(listing) if poll_account_choices(form.watch, listing).is_empty() => Some(
                if form.watch == PollWatch::NewMail {
                    NO_MAILBOXES
                } else {
                    NO_GITHUB_ACCOUNTS
                }
                .to_owned(),
            ),
            Some(_) if form.account.is_empty() => Some(POLL_ACCOUNT_NEEDED.to_owned()),
            Some(_) => None,
        });
        // "Choose an account." is the status line here, not a choice.
        let choices = listing
            .map(|listing| poll_account_options(&form, listing))
            .unwrap_or_default()
            .into_iter()
            .filter(|(id, _)| !id.is_empty());
        let accounts = div()
            .debug_selector(|| "desktop-app-poll-account".to_string())
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(muted(POLL_ACCOUNT_LABEL))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(choices.map(|(id, label)| {
                        let chosen = form.account == id;
                        let selector = format!("desktop-app-poll-account-{id}");
                        control(SharedString::from(selector.clone()), &label, off)
                            .debug_selector(move || selector)
                            .aria_selected(chosen)
                            .when(chosen, |button| button.bg(theme::selection()))
                            .when(!off, |button| {
                                button.on_activate(cx, move |this, _, cx| {
                                    this.choose_poll_account(id.clone(), cx)
                                })
                            })
                    })),
            )
            .when_some(status, |el, status| {
                el.child(
                    div()
                        .id("desktop-app-poll-status")
                        .debug_selector(|| "desktop-app-poll-status".to_string())
                        .role(Role::Status)
                        .child(muted(status)),
                )
            });
        div()
            .debug_selector(|| "desktop-app-poll".to_string())
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(disabled, |el, reason| {
                el.child(
                    div()
                        .id("desktop-app-poll-off")
                        .debug_selector(|| "desktop-app-poll-off".to_string())
                        .role(Role::Status)
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(theme::durian_300())
                        .child(reason),
                )
            })
            .child(watches)
            .child(accounts)
            .when(form.watch != PollWatch::NewMail, |el| {
                el.child(
                    div()
                        .debug_selector(|| "desktop-app-poll-repo".to_string())
                        .child(field(REPO_LABEL, &poll.repo, false, off)),
                )
            })
            .child(
                div()
                    .debug_selector(|| "desktop-app-poll-minutes".to_string())
                    .child(field(MINUTES_LABEL, &poll.minutes, false, off)),
            )
    }

    /// Answer the listing request as the server would.
    #[cfg(test)]
    pub(super) fn answer_poll_apps_for_test(
        &mut self,
        result: Result<AppsListing, ServerError>,
        cx: &mut Context<'_, Self>,
    ) {
        let generation = self.poll_apps.generation;
        self.poll_apps_answered(generation, result, cx);
    }

    #[cfg(test)]
    pub(super) fn poll_apps_requests_for_test(&self) -> Vec<String> {
        self.poll_apps.requests.clone()
    }
}

#[cfg(test)]
mod tests;
