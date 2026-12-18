use super::{OpenSettings, Page};

#[gpui::test]
fn clearing_registry_overrides_restores_the_managed_launcher(cx: &mut gpui::TestAppContext) {
    let (ws, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    ws.update_in(cx, |_, w, cx| {
        let instance = serde_json::from_value(serde_json::json!({
            "id":"work","name":"Work","command":"/managed/launcher","args":["--acp"],
            "registry":{"agent_id":"fixture","distribution":"npm","version":"1",
                "executable_override":"my-agent","auth_method_id":"account"}
        }))
        .unwrap();
        let editor = super::ProviderEditor::new(Some(instance), w, cx);
        assert_eq!(editor.value(cx).unwrap().executable(), "my-agent");
        editor
            .registry
            .executable_override
            .update(cx, |f, c| f.replace_all("", w, c));
        editor
            .registry
            .auth_method
            .update(cx, |f, c| f.replace_all("", w, c));
        let value = editor.value(cx).unwrap();
        assert_eq!(value.executable(), "/managed/launcher");
        assert_eq!(value.args, ["--acp"]);
        let origin = value.registry.unwrap();
        assert_eq!(origin.agent_id, "fixture");
        assert!(origin.auth_method_id.is_none() && origin.executable_override.is_none());
    });
}

#[gpui::test]
fn new_instance_id_follows_the_label_until_the_user_enters_one(cx: &mut gpui::TestAppContext) {
    let (ws, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    ws.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.open_provider_editor(None, w, cx);
        assert!(
            ws.provider_editor.as_ref().unwrap().registry.entry == super::registry::Entry::Browse
        );
        ws.choose_registry_entry(super::registry::Entry::ById, w, cx);
        ws.submit_provider_editor(w, cx);
        assert_eq!(
            ws.provider_editor.as_ref().unwrap().error.as_deref(),
            Some("Enter an official registry agent ID.")
        );
        ws.choose_registry_entry(super::registry::Entry::Local, w, cx);
        ws.submit_provider_editor(w, cx);
        assert!(ws.provider_editor.as_ref().unwrap().error.is_some());
        ws.provider_editor
            .as_ref()
            .unwrap()
            .command
            .update(cx, |f, cx| f.replace_all("example-acp", w, cx));
        ws.submit_provider_editor(w, cx);
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, w, cx| {
        let e = ws.provider_editor.as_ref().unwrap();
        assert!(e.page == Page::Details);
        e.name.update(cx, |f, cx| f.replace_all("Work Lab", w, cx));
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, w, cx| {
        let e = ws.provider_editor.as_ref().unwrap();
        assert_eq!(e.id.read(cx).value().as_ref(), "work-lab");
        e.id.update(cx, |f, cx| f.replace_all("my_agent", w, cx));
        e.name
            .update(cx, |f, cx| f.replace_all("Renamed lab", w, cx));
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, w, cx| {
        let value = ws.provider_editor.as_ref().unwrap().value(cx).unwrap();
        assert_eq!(value.id, "my_agent");
        assert_eq!(value.name, "Renamed lab");
        ws.dismiss_provider_editor(w, cx);
        assert!(ws.provider_editor.is_none() && ws.settings_visible());
    });
}
