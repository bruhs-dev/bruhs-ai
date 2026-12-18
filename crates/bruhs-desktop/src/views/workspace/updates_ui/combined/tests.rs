use super::{
    AppInstall, CombinedEvent, CombinedRun, Targets, UpdateChoice, UpdateReceipt, RESTART_SECONDS,
};
use bruhs_core::updates::release::StageProgress;
use bruhs_models::{
    agent::AgentProvider,
    time::EpochMs,
    updates::{ProviderRun, RunOutcome, RunPhase},
};
use std::collections::HashSet;

fn batch() -> CombinedRun {
    CombinedRun::new(&Targets {
        version: Some("0.2.0".into()),
        peers: vec![],
        providers: vec![(AgentProvider::Codex, "1.0".into())],
        registry: vec![("fixture".into(), "1.0".into())],
    })
}

fn ready() -> AppInstall {
    AppInstall::Ready {
        version: "0.2.0".into(),
        staged: "fixture.app".into(),
        restart_error: None,
    }
}

fn installed() -> ProviderRun {
    ProviderRun {
        id: 42,
        provider: AgentProvider::Codex,
        phase: RunPhase::Finished,
        started_at: EpochMs::now(),
        finished_at: Some(EpochMs::now()),
        command: None,
        last_line: None,
        from_version: None,
        to_version: None,
        outcome: Some(RunOutcome::Updated),
        message: None,
        output: String::new(),
    }
}

#[test]
fn selection_keeps_only_the_updates_named_by_the_action() {
    let available = Targets {
        version: Some("0.2.0".into()),
        peers: Vec::new(),
        providers: vec![
            (AgentProvider::Claude, "2.1.332".into()),
            (AgentProvider::Codex, "0.172.0".into()),
        ],
        registry: Vec::new(),
    };
    let default = available.clone().selected(&HashSet::new());
    assert!(default.version.is_none());
    assert_eq!(default.action_label(&[]), "Update 2 providers");
    let mut toggled = HashSet::from([UpdateChoice::Provider(AgentProvider::Codex)]);
    let claude = available.clone().selected(&toggled);
    assert_eq!(
        claude.providers,
        [(AgentProvider::Claude, "2.1.332".into())]
    );
    assert_eq!(claude.action_label(&[]), "Update Claude Code");
    toggled.insert(UpdateChoice::Bruhs);
    assert_eq!(
        available.clone().selected(&toggled).action_label(&[]),
        "Update 2 items and restart",
    );
    toggled.insert(UpdateChoice::Provider(AgentProvider::Claude));
    let app_only = available.selected(&toggled);
    assert_eq!(app_only.provider_count(), 0);
    assert_eq!(app_only.version.as_deref(), Some("0.2.0"));
    assert_eq!(app_only.action_label(&[]), "Update Bruhs and restart");
}

#[test]
fn countdown_waits_for_each_selected_provider_and_the_exact_verified_release() {
    let mut r = batch();
    let mut provider = installed();
    assert!(r.tick(&ready(), std::slice::from_ref(&provider)).is_none());
    assert_eq!(r.completed(), 0);
    r.provider_started(AgentProvider::Codex, Ok(provider.id));
    r.registry_finished("another", None);
    provider.phase = RunPhase::Installing;
    assert!(r.tick(&ready(), std::slice::from_ref(&provider)).is_none());
    assert_eq!(r.completed(), 0);
    provider.phase = RunPhase::Finished;
    assert!(r.tick(&ready(), &[provider]).is_none());
    assert_eq!(r.completed(), 1);
    r.registry_finished("fixture", Some("offline"));
    let download = AppInstall::Staging {
        version: r.version.clone().unwrap(),
        progress: StageProgress::Verifying,
    };
    assert!(r.tick(&download, &[]).is_none());
    assert_eq!(r.seconds, None);
    for remaining in (1..=RESTART_SECONDS).rev() {
        assert!(r.tick(&ready(), &[]).is_none());
        assert_eq!(r.seconds, Some(remaining));
    }
    let Some(CombinedEvent::Restart(receipt)) = r.tick(&ready(), &[]) else {
        panic!("expected restart");
    };
    assert!(receipt.warning);
    assert!(receipt.summary.contains("1 succeeded, 1 failed."));
    assert!(receipt.summary.contains("fixture: offline"));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("receipt");
    receipt.save(&path).unwrap();
    let (message, warning) = UpdateReceipt::take(&path, "v0.2.0", None).unwrap();
    assert!(warning && message.contains("updated to v0.2.0"));
    assert!(UpdateReceipt::take(&path, "v0.2.0", None).is_none());
    receipt.save(&path).unwrap();
    assert!(UpdateReceipt::take(&path, "0.1.0", None)
        .unwrap()
        .0
        .contains("did not apply"));
}

#[test]
fn a_failed_download_or_replaced_release_finishes_without_a_restart() {
    let mut r = batch();
    r.provider_started(AgentProvider::Codex, Err("start failed".into()));
    r.registry_finished("fixture", None);
    let failed = AppInstall::Failed {
        version: "0.2.0".into(),
        error: "checksum mismatch".into(),
        at: std::time::Instant::now(),
    };
    let Some(CombinedEvent::Finished(message, true)) = r.tick(&failed, &[]) else {
        panic!("expected failure");
    };
    assert!(message.contains("checksum mismatch") && message.contains("start failed"));
    let another = AppInstall::Ready {
        version: "0.3.0".into(),
        staged: "other.app".into(),
        restart_error: None,
    };
    assert!(matches!(
        r.tick(&another, &[]),
        Some(CombinedEvent::Finished(_, true))
    ));
}
