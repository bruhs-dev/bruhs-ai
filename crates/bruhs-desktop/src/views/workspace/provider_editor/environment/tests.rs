use super::{AcpVariable, Source, Uuid, VariableRow};
use crate::views::workspace::{tests::thread_menu_workspace, OpenSettings};
#[gpui::test]
fn saved_sensitive_value_stays_redacted_and_replacement_gets_a_fresh_key(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.open_provider_editor(None, w, cx);
        let original = AcpVariable::Device {
            revision: Uuid::new_v4(),
        };
        let editor = ws.provider_editor.as_mut().unwrap();
        editor
            .variables
            .push(VariableRow::new("TOKEN", Some(&original), w, cx));
        assert!(editor.variables[0].redacted(cx));
        assert_eq!(editor.environment(cx).unwrap()["TOKEN"], original);
        assert!(editor.device_values(cx).is_empty());
        editor.variables[0]
            .value
            .update(cx, |v, cx| v.replace_all("new test value", w, cx));
        let changed = editor.environment(cx).unwrap();
        let AcpVariable::Device { revision } = changed["TOKEN"] else {
            panic!("device variable")
        };
        assert_ne!(changed["TOKEN"], original);
        assert_eq!(
            editor.device_values(cx)[&revision].as_str(),
            "new test value"
        );
        let mut duplicate = VariableRow::new("TOKEN", None, w, cx);
        duplicate.source = Source::Plain;
        editor.variables.push(duplicate);
        assert!(editor.environment(cx).unwrap_err().contains("twice"));
    });
}
