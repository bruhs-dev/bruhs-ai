use super::*;
use bruhs_models::{
    crew::{create_command, AccessLevel, BruhLook},
    imports::prefill_from_persona,
};
use std::fs;

#[test]
fn move_in_real_scanner_only_reads_synthetic_personas_and_recovers_from_bad_paths() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let home = root.path();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = Host {
        roots: AgentRoots::under(home),
        runtime: runtime.handle().clone(),
    };
    let workspace = home.join("clawd");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("IDENTITY.md"), "- **Name:** Hazel").unwrap();
    fs::write(workspace.join("SOUL.md"), "Be concise.").unwrap();
    fs::write(workspace.join("USER.md"), "Likes tea.").unwrap();
    let missing = home.join("missing");
    assert!(host
        .scan(ImportSource::OpenClaw, Some(missing.to_str().unwrap()))
        .is_err());
    let scan = host.scan(ImportSource::OpenClaw, None).unwrap();
    assert_eq!(scan.personas.len(), 1);
    let prefill = prefill_from_persona(&scan.personas[0]);
    assert_eq!(prefill.draft.name, "Hazel");
    assert!(prefill.draft.instructions.contains("Be concise."));
    assert!(!prefill.draft.instructions.contains("Likes tea."));
    assert!(prefill.memory.contains("Likes tea."));
    let mut change = create_command(
        bruhs_models::Uuid::new_v4().to_string(),
        &prefill.draft,
        BruhLook::default(),
        None,
    );
    let ReactiveCommand::CreateBruh { access, .. } = &mut change else {
        panic!()
    };
    access.level = AccessLevel::Full;
    assert_eq!(
        host.change(change).unwrap_err(),
        "Unsupported Move in change."
    );
    let hermes = home.join(".hermes");
    fs::create_dir_all(hermes.join("memories")).unwrap();
    fs::write(hermes.join("SOUL.md"), "Follow the checklist.").unwrap();
    fs::write(hermes.join("memories/USER.md"), "Likes pears.").unwrap();
    let scan = host
        .scan(ImportSource::Hermes, Some(hermes.to_str().unwrap()))
        .unwrap();
    assert_eq!(scan.personas.len(), 1);
    assert!(scan.personas[0].memory.contains("Likes pears."));
    assert_eq!(
        fs::read_to_string(workspace.join("USER.md")).unwrap(),
        "Likes tea."
    );
}
