use super::super::fixtures::{preview, ID};
use super::super::tests::{
    bounds, click, focused, page, rendered, requests, server, type_into, value, wait, GOOD,
};
use super::{outcome, Restoring};
use crate::server_client::ServerError;
use bruhs_models::backup::{
    preview_facts, ApplyAccepted, BackupOverview, JobState, PendingRestore, RestoreResult,
    RestoreSource, RestoreStatus, StagedRestore, PARKED_STAYED, PASSWORD_SHORT, RECORDING_FIRST,
    RESTORED, RESTORE_ROLLED_BACK,
};
use bruhs_models::EpochMs;
use gpui::TestAppContext;
use std::cell::Cell;
use std::rc::Rc;

/// The fixture overview with an opened backup waiting on its preview.
fn staged() -> BackupOverview {
    BackupOverview {
        staged: Some(StagedRestore { preview: preview() }),
        ..super::super::fixtures::overview()
    }
}

#[gpui::test]
fn the_preview_uses_the_shared_lines(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    *server(&view, cx).overview.borrow_mut() = Some(staged());
    view.update(cx, |view, cx| view.reload(cx));
    cx.run_until_parked();
    let lines = preview_facts(&preview(), crate::launcher::version());
    assert!(lines.len() >= 5, "{lines:?}");
    let mut last = None;
    for index in 0..lines.len() {
        let at = bounds(cx, &format!("desktop-backup-preview-line-{index}"));
        assert!(last.is_none_or(|last| at.top() > last), "line {index}");
        last = Some(at.top());
    }
    assert!(!rendered(
        cx,
        &format!("desktop-backup-preview-line-{}", lines.len())
    ));
    let warning = bounds(cx, "desktop-backup-replace-warning");
    let replace = bounds(cx, "desktop-backup-replace");
    let cancel = bounds(cx, "desktop-backup-cancel");
    assert!(last.is_some_and(|last| last < warning.top()));
    assert!(warning.bottom() <= replace.top());
    assert!(replace.right() <= cancel.left(), "Replace, then Cancel");
    // The form steps aside while the preview waits for an answer.
    assert!(!rendered(cx, "desktop-backup-choose"));
    // Cancel drops the opened backup and the form comes back.
    *server(&view, cx).overview.borrow_mut() = Some(super::super::fixtures::overview());
    click(cx, "desktop-backup-cancel");
    assert!(requests(&view, cx).contains(&format!("DELETE /api/backup/restore/{ID}")));
    assert!(rendered(cx, "desktop-backup-choose"));
    assert!(!rendered(cx, "desktop-backup-preview"));
}

/// The brief's test: a server answering `ApplyAccepted` makes the app
/// say it is stopping and start itself again, once.
#[gpui::test]
fn replace_asks_then_relaunches(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    let fake = server(&view, cx);
    *fake.overview.borrow_mut() = Some(staged());
    let relaunched = Rc::new(Cell::new(0));
    let count = relaunched.clone();
    view.update(cx, |view, cx| {
        view.relaunch = Rc::new(move |_| count.set(count.get() + 1));
        view.reload(cx);
    });
    cx.run_until_parked();
    // The preview asks: its warning, then Replace my data and Cancel.
    assert!(rendered(cx, "desktop-backup-replace-warning"));
    // No answer yet: STOPPING shows from the press, nothing restarts.
    click(cx, "desktop-backup-replace");
    assert_eq!(
        requests(&view, cx).last().map(String::as_str),
        Some("POST /api/backup/restore/apply")
    );
    let apply = fake.last_apply.borrow().clone().unwrap();
    assert_eq!(apply.source, RestoreSource::Staged { id: ID.into() });
    assert!(apply.replace && apply.from_desktop);
    assert!(
        rendered(cx, "desktop-backup-stopping"),
        "STOPPING from the press"
    );
    wait(cx, 2_000);
    assert_eq!(relaunched.get(), 0, "nothing restarts before the answer");
    // A second page state where the server answers at once.
    view.update(cx, |view, cx| {
        view.busy = false;
        view.restore.step = Restoring::Preview(Box::new(preview()));
        cx.notify();
    });
    fake.applies.borrow_mut().push_back(Ok(ApplyAccepted {
        service_stopped: true,
    }));
    cx.run_until_parked();
    click(cx, "desktop-backup-replace");
    assert!(rendered(cx, "desktop-backup-stopping"));
    view.read_with(cx, |view, _| {
        assert_eq!(view.restore.step, Restoring::Stopping);
    });
    wait(cx, 1_000);
    assert_eq!(relaunched.get(), 1);
    wait(cx, 5_000);
    assert_eq!(relaunched.get(), 1, "once");
    assert!(
        view.read_with(cx, |view, _| view.busy),
        "every action waits"
    );
}

#[gpui::test]
fn a_refused_replace_goes_back_to_the_preview(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    let fake = server(&view, cx);
    *fake.overview.borrow_mut() = Some(staged());
    fake.applies
        .borrow_mut()
        .push_back(Err(ServerError::Status {
            request: "POST /api/backup/restore/apply".into(),
            code: reqwest::StatusCode::CONFLICT,
            body: serde_json::json!({ "error": RECORDING_FIRST }).to_string(),
        }));
    view.update(cx, |view, cx| {
        view.relaunch = Rc::new(|_| panic!("a refused restore never restarts"));
        view.reload(cx);
    });
    cx.run_until_parked();
    click(cx, "desktop-backup-replace");
    wait(cx, 1_000);
    assert!(rendered(cx, "desktop-backup-preview"));
    assert!(rendered(cx, "desktop-backup-restore-error"));
    view.read_with(cx, |view, _| {
        assert!(!view.busy);
        assert_eq!(view.restore.error.as_deref(), Some(RECORDING_FIRST));
    });
    assert_eq!(
        requests(&view, cx).last().map(String::as_str),
        Some("GET /api/backup"),
        "a restore that waits shows once the overview is read again"
    );
}

#[gpui::test]
fn changing_the_backup_file_clears_only_its_password(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    click(cx, "desktop-backup-choose");
    cx.simulate_path_prompt_response(|_| Some(vec!["/tmp/first.bruhsbak".into()]));
    cx.run_until_parked();
    let password = view.read_with(cx, |view, _| view.restore.password.clone());
    cx.simulate_input(GOOD);
    assert_eq!(value(cx, &password), GOOD);
    click(cx, "desktop-backup-choose");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(value(cx, &password), GOOD);
    click(cx, "desktop-backup-choose");
    cx.simulate_path_prompt_response(|_| Some(vec!["/tmp/second.bruhsbak".into()]));
    cx.run_until_parked();
    assert!(value(cx, &password).is_empty());
    assert!(server(&view, cx).last_open.borrow().is_none());
}

#[gpui::test]
fn a_chosen_file_opens_with_its_password(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    let fake = server(&view, cx);
    // Nothing chosen: no password field and no Open backup yet.
    assert!(rendered(cx, "desktop-backup-choose"));
    assert!(!rendered(cx, "desktop-backup-open"));
    click(cx, "desktop-backup-choose");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![
            "/Users/me/bruhs-backup-2026-11-20-0930.bruhsbak".into()
        ])
    });
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-backup-chosen"));
    let password = view.read_with(cx, |view, _| view.restore.password.clone());
    assert!(cx.update(|_, cx| password.read(cx).is_masked()));
    // A password the rule refuses is emptied and refused before any work.
    type_into(cx, &password, "short");
    click(cx, "desktop-backup-open");
    assert!(value(cx, &password).is_empty());
    assert_eq!(
        view.read_with(cx, |view, _| view.restore.error.clone())
            .as_deref(),
        Some(PASSWORD_SHORT)
    );
    // The server checks it, then the opened backup's preview comes.
    fake.jobs.borrow_mut().extend([
        JobState::Running {
            done_bytes: 1,
            total_bytes: 9,
            step: bruhs_models::backup::JobStep::Checking,
        },
        JobState::Opened {
            preview: Box::new(preview()),
        },
    ]);
    type_into(cx, &password, GOOD);
    click(cx, "desktop-backup-open");
    assert!(
        value(cx, &password).is_empty(),
        "read and emptied on submit"
    );
    assert_eq!(
        fake.last_open.borrow().as_deref(),
        Some("/Users/me/bruhs-backup-2026-11-20-0930.bruhsbak")
    );
    assert!(!requests(&view, cx).concat().contains(GOOD));
    assert!(rendered(cx, "desktop-backup-restore-progress"));
    assert!(!rendered(cx, "desktop-backup-open"));
    assert!(!rendered(cx, "desktop-backup-choose"));
    assert!(rendered(cx, "desktop-backup-open-cancel"));
    wait(cx, 500);
    assert!(rendered(cx, "desktop-backup-preview"));
    let cancel = view.read_with(cx, |view, _| view.restore.cancel_focus.clone());
    assert_eq!(focused(cx), Some(cancel), "the preview's safe choice");
}

#[test]
fn the_outcome_comes_from_the_status() {
    let result = |warnings: Vec<String>| RestoreResult {
        applied_at_ms: EpochMs::saturating_from_i64(1),
        stamp: "2026-11-20-0930-0a1f".into(),
        warnings,
    };
    let status = |pending, result| RestoreStatus { pending, result };
    assert_eq!(
        outcome(&status(None, Some(result(vec![PARKED_STAYED.into()])))),
        Some(Restoring::Finished {
            lines: vec![RESTORED.into(), PARKED_STAYED.into()],
            rolled_back: false,
        })
    );
    assert_eq!(
        outcome(&status(
            None,
            Some(result(vec![RESTORE_ROLLED_BACK.into()]))
        )),
        Some(Restoring::Finished {
            lines: vec![RESTORE_ROLLED_BACK.into()],
            rolled_back: true,
        })
    );
    assert_eq!(
        outcome(&status(Some(PendingRestore::default()), None)),
        Some(Restoring::Pending)
    );
    assert_eq!(outcome(&status(None, None)), None);
}

#[gpui::test]
fn only_this_launchs_restore_shows_its_outcome(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, true);
    let made_at = view.read_with(cx, |view, _| view.made_at);
    let at = |ms: i64| RestoreStatus {
        pending: None,
        result: Some(RestoreResult {
            applied_at_ms: EpochMs::saturating_from_i64(made_at.as_millis() - ms),
            stamp: "2026-11-20-0930-0a1f".into(),
            warnings: Vec::new(),
        }),
    };
    view.update(cx, |view, cx| {
        view.status_answered(&at(24 * 60 * 60 * 1000), cx)
    });
    assert_eq!(
        view.read_with(cx, |view, _| view.restore.step.clone()),
        Restoring::Idle
    );
    view.update(cx, |view, cx| view.status_answered(&at(5_000), cx));
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-backup-restored"));
    assert!(rendered(cx, "desktop-backup-choose"), "the form comes back");
}
