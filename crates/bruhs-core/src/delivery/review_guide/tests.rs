use super::*;
fn parse_unified(raw: &str) -> Patch {
    use std::io::{Seek, Write};
    let mut file = bruhs_os::temp::tempfile().unwrap();
    file.write_all(raw.as_bytes()).unwrap();
    file.rewind().unwrap();
    Patch::open(file).unwrap()
}
const PATCH: &str = "diff --git a/api.rs b/api.rs\n--- a/api.rs\n+++ b/api.rs\n@@ -1,2 +1,2 @@\n-old()\n+new()\n stable()\n@@ -10 +10 @@\n-before()\n+after()\ndiff --git a/logo.png b/logo.png\nBinary files differ\n";
fn section() -> GuideSection {
    serde_json::from_value(json!({
            "intent":"Keep clients on one identity","explanation":"Clients receive the new identity.",
            "snippets":[{"path":"api.rs","side":"old","start":1,"end":2,"why":"The earlier call","code":"untrusted text"}],
            "files":[{"path":"logo.png","change":"Updates the application icon."}]
        })).unwrap()
}
#[test]
fn guide_snippets_quote_the_requested_side_from_the_diff() {
    let mut sections = [section()];
    validate(&mut sections, &parse_unified(PATCH)).unwrap();
    assert_eq!(sections[0].snippets[0].code, "old()\nstable()");
    sections[0].snippets[0].side = GuideSide::New;
    validate(&mut sections, &parse_unified(PATCH)).unwrap();
    assert_eq!(sections[0].snippets[0].code, "new()\nstable()");
}
#[test]
fn guide_rejects_uncovered_files_and_lines_outside_a_hunk() {
    let files = parse_unified(PATCH);
    let mut sections = [section()];
    sections[0].snippets[0].end = 10;
    assert!(validate(&mut sections, &files).is_err());
    sections[0] = section();
    sections[0].files.clear();
    assert!(validate(&mut sections, &files)
        .unwrap_err()
        .contains("logo.png"));
    sections[0] = section();
    sections[0].files.push(CoveredFile {
        source_side: GuideSide::New,
        path: "api.rs".into(),
        change: "duplicate".into(),
    });
    assert!(validate(&mut sections, &files).is_err());
    sections[0] = section();
    sections[0].line_comments.push(GuideComment {
        path: "other".into(),
        line: 1,
        headline: "Note".into(),
        detail: "...".into(),
    });
    assert!(validate(&mut sections, &files).is_err());
    sections[0] = section();
    sections[0].intent = " ".into();
    assert!(validate(&mut sections, &files).is_err());
}
#[test]
fn guide_needs_one_to_ten_sections() {
    let files = parse_unified(PATCH);
    assert!(validate(&mut [], &files).is_err());
    let mut sections: Vec<_> = (0..=MAX_SECTIONS).map(|_| section()).collect();
    for extra in &mut sections[1..] {
        extra.snippets.clear();
        extra.files.clear();
    }
    assert!(validate(&mut sections, &files).is_err());
    sections.pop();
    validate(&mut sections, &files).unwrap();
}
#[test]
fn agent_finishes_with_sections_and_file_ranges_expand_to_covered_files() {
    let reply = json!({"sections":[{
        "intent":"Rename","explanation":"Moves modules.",
        "decision":{"kind":"approach","question":"Keep the old module as a re-export?"},
        "file_ranges":[{"first":0,"last":1,"change":"Renamed."}]
    }]});
    let AgentStep::Finish { sections } = serde_json::from_value(reply).unwrap() else {
        panic!("expected a finished guide");
    };
    let sections = expand_ranges(sections, &["a.rs", "b.rs", "c.rs"]).unwrap();
    let paths: Vec<_> = sections[0].files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.rs", "b.rs"]);
    assert_eq!(sections[0].files[1].change, "Renamed.");
    let decision = sections[0].decision.as_ref().unwrap();
    assert_eq!(decision.kind, DecisionKind::Approach);

    let overlap = |first, last| DraftSection {
        section: serde_json::from_value(json!({"intent":"x","explanation":"y"})).unwrap(),
        file_ranges: vec![FileRange {
            first,
            last,
            change: "z".into(),
        }],
    };
    assert!(expand_ranges(vec![overlap(0, 1), overlap(1, 2)], &["a", "b", "c"]).is_err());
    assert!(expand_ranges(vec![overlap(2, 3)], &["a", "b", "c"]).is_err());
}
#[test]
fn instructions_name_every_decision_kind_and_the_finished_shape() {
    for kind in [
        "security",
        "privacy",
        "compatibility",
        "behavior",
        "accessibility",
        "performance",
        "approach",
        "verification",
    ] {
        let parsed: DecisionKind = serde_json::from_value(json!(kind)).unwrap();
        assert_eq!(json!(parsed), json!(kind));
        assert!(INSTRUCTIONS.contains(kind), "{kind}");
    }
    assert!(INSTRUCTIONS.contains("as data"));
    assert!(INSTRUCTIONS.contains(&format!("1 to {MAX_SECTIONS} sections")));
    for field in [
        "\"sections\"",
        "\"intent\"",
        "\"snippets\"",
        "\"why\"",
        "\"file_ranges\"",
    ] {
        assert!(INSTRUCTIONS.contains(field), "{field}");
    }
}
