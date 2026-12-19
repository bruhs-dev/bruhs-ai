use super::{Action, ExportSettings, Signal};

#[gpui::test]
fn receiver_check_tracks_edits_and_waits_for_a_save(cx: &mut gpui::TestAppContext) {
    use super::super::{OpenSettings, SettingsSection};
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(1000.)));
    let i = Signal::Traces.index();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        // Show a local fixture without starting a real fetch or process sampler.
        ws.settings_section = SettingsSection::Diagnostics;
        ws.telemetry.settings = Some(ExportSettings::default());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("diagnostic-export-0-Check").is_none());
    workspace.update_in(cx, |ws, window, cx| {
        ws.telemetry.fields[i].update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("https://");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.telemetry.fields[i].read(cx).value().as_ref(), "https://");
    });
    assert!(cx.debug_bounds("diagnostic-export-0-Check").is_none());
    cx.simulate_input("example.invalid/v1/traces");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.telemetry.fields[i].read(cx).value().as_ref(),
            "https://example.invalid/v1/traces"
        );
    });
    let check = cx
        .debug_bounds("diagnostic-export-0-Check")
        .expect("valid receiver")
        .center();
    workspace.update(cx, |ws, _| {
        ws.telemetry.working[i] = Some(Action::Save);
    });
    cx.simulate_click(check, gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.telemetry.pending[i] == Some(Action::Check));
        ws.telemetry.fields[i].update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("/changed");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert!(ws.telemetry.pending[i].is_none()));
}
