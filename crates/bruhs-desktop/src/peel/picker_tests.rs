use super::*;
use bruhs_core::agent_extensions::availability::ProviderAvailability;

pub(super) fn hold_claude() {
    ProviderAvailability::set_enabled(AgentProvider::Claude, false).expect("hold Claude");
}

pub(super) fn release_claude() {
    ProviderAvailability::set_enabled(AgentProvider::Claude, true).expect("release Claude");
}

pub(super) fn choose_copper(ui: &mut Session<impl App>) {
    assert!(ui.input("model", Input::Activate));
    let mut requests = ui.take_requests();
    let request = requests.pop().expect("catalog request");
    let availability = requests.pop().and_then(|r| r.key());
    assert_eq!(availability, Some("model-availability"));
    assert!(ui.complete(request.run().expect("catalog response")));
    assert!(ui.input("model-query", Input::Edit("acp/missing/model".into())));
    assert!(!ui.input("model-query", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("copper".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.dismiss_dialog());
}
