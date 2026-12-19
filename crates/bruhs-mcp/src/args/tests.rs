use super::*;
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WithId {
    id: BoundedId<4>,
}

#[test]
fn bounded_ids_are_non_blank_and_capped_in_bytes() {
    let ok: WithId = serde_json::from_value(json!({"id":"abcd"})).unwrap();
    assert_eq!(ok.id.as_str(), "abcd");
    for bad in [
        json!(""),
        json!("  "),
        json!("abcde"),
        json!("éé€"),
        json!(1),
    ] {
        assert!(
            serde_json::from_value::<WithId>(json!({"id": bad})).is_err(),
            "{bad}"
        );
    }
    assert!(serde_json::from_value::<WithId>(json!({})).is_err());
}

#[test]
fn the_tool_id_bound_is_the_advertised_128_bytes() {
    assert!(ToolId::try_from("x".repeat(128)).is_ok());
    assert!(ToolId::try_from("x".repeat(129)).is_err());
}

#[test]
fn query_and_offset_caps_match_the_specific_readers() {
    let page: ReadPage = parse("t", &Value::Null).unwrap();
    assert_eq!(
        (page.query.into_string(), page.offset.get()),
        (String::new(), 0)
    );
    assert!(parse::<ReadPage>("t", &json!({"query":"x".repeat(512),"offset":100_000})).is_ok());
    for bad in [
        json!({"query":"x".repeat(513)}),
        json!({"offset":100_001}),
        json!({"offset":-1}),
        json!({"offset":1.5}),
        json!({"query":1}),
    ] {
        assert!(parse::<ReadPage>("t", &bad).is_err(), "{bad}");
    }
}

#[test]
fn lenient_pages_ignore_extras_and_strict_pages_reject_them() {
    let extra = json!({"offset":1,"limit":5});
    assert!(parse::<ReadPage>("t", &extra).is_ok());
    assert!(parse::<StrictReadPage>("t", &extra).is_err());
}

#[test]
fn schema_errors_name_the_tool_and_the_field() {
    let error = parse::<StrictReadPage>("bruhs_read_people", &json!({"person_id":"p"}))
        .unwrap_err()
        .to_string();
    assert!(error.contains("bruhs_read_people"), "{error}");
    assert!(error.contains("person_id"), "{error}");
}
