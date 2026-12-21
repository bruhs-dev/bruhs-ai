use super::*;
pub(super) fn bruh(id: &str, name: &str) -> BruhState {
    serde_json::from_value(
        serde_json::json!({"agent_id":id,"name":name,"look":{},"access":{},"status":"asleep"}),
    )
    .unwrap()
}
pub(super) fn data() -> ReactiveSnapshot {
    let mut s = ReactiveSnapshot {
        protocol: CREW_PROTOCOL,
        ..Default::default()
    };
    for (id, name) in [("ada", "Ada"), ("sol", "Sol")] {
        s.agents.push(ReactiveAgent {
            id: id.into(),
            name: name.into(),
            instructions: "Review orchard notes.".into(),
            memory: "Keep this.".into(),
            model: WriterCatalog::saved_model_metadata().models[0].id.clone(),
            project_path: PROJECT.into(),
            enabled: true,
        });
        s.bruhs.push(bruh(id, name));
    }
    s.rooms.push(RoomState {
        room: Room {
            id: "orchard".into(),
            name: "Orchard".into(),
            members: vec!["ada".into(), "sol".into()],
            lead: Some("ada".into()),
        },
        last_seq: 1,
        working: Vec::new(),
    });
    s.proposals.push(ReactiveProposal {
        id: "proposal".into(),
        status: ProposalStatus::Pending,
        created_at: bruhs_models::EpochMs::saturating_from_i64(1),
        change: ReactiveChange::SetMemory {
            agent_id: "ada".into(),
            memory: "New memory.".into(),
        },
    });
    s
}
