use super::{release, AppInstall, DesktopUpdates, UpdateTrack};
use gpui::AppContext as _;

#[gpui::test]
fn failed_restart_skips_background_download_until_retry_or_a_new_version(
    cx: &mut gpui::TestAppContext,
) {
    // Staging reports progress from the desktop Tokio runtime to GPUI.
    cx.executor().allow_parking();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let record = dir.path().join("update.install");
    std::fs::write(&record, "0.5.0\n0.6.0\nreplace\n").unwrap();
    cx.update(|cx| cx.set_global(crate::app_state::DesktopState::new().unwrap()));
    for (offered, retry) in [("0.6.0", false), ("0.6.0", true), ("0.7.0", false)] {
        let updates = cx.new(|cx| DesktopUpdates::new(UpdateTrack::Stable, cx));
        updates.update(cx, |updates, cx| {
                updates.bundle = Some(dir.path().join("Bruhs.app"));
                updates.last_restart_failure = release::FailedRestart::read(&record, "0.5.0");
                updates.report = Some(serde_json::from_value(serde_json::json!({
                    "checked_at": 0, "providers": [], "app": {
                        "state": "behind", "release": {
                            "current_version": "0.5.0", "latest_version": offered,
                            "download_url": "http://127.0.0.1:0/update.zip", "sha256": "0".repeat(64)
                        }
                    }
                })).unwrap());
                updates.stage_app_update(false, cx);
                if offered == "0.6.0" {
                    assert!(matches!(&updates.install, AppInstall::Failed { error, .. } if error.contains("Finder")));
                }
                if retry {
                    updates.stage_app_update(true, cx);
                }
                assert_eq!(matches!(updates.install, AppInstall::Staging { .. }), retry || offered == "0.7.0");
            });
    }
}
