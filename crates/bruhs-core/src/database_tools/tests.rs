use super::*;
#[test]
fn tools_expose_only_read_operations_and_no_project_override() {
    let tools = tools();
    let names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["database_connections", "database_schema", "database_query"]
    );
    assert!(serde_json::from_value::<ToolArgs>(json!({"id":bruhs_models::Uuid::new_v4(),"revision":1,"sql":"SELECT 1","project_path":"/elsewhere"})).is_err());
}
