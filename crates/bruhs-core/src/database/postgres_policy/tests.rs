use super::*;
#[test]
fn parsed_sql_rejects_hidden_commands_functions_types_and_operators() {
    for sql in [
        "SELECT public.dblink_exec('x','UPDATE customers SET name=1')",
        "SELECT pg_catalog.query_to_xml('DELETE FROM customers RETURNING *',true,false,'')",
        "SELECT pg_catalog.pg_logical_emit_message(false,'x','data')",
        "SELECT pg_catalog.set_config('transaction_read_only','off',true)",
        "SELECT 'x'::public.bad",
        "SELECT 1 OPERATOR(public.+) 2",
        "SELECT * INTO bad FROM customers",
        "WITH x AS (DELETE FROM customers RETURNING *) SELECT * FROM x",
        "SELECT 1;SELECT 2",
        "SELECT * FROM public.dblink('x','x') AS x(id int)",
    ] {
        assert!(check(sql).is_err(), "allowed {sql}");
    }
    let checked = check(
        "SELECT id,lower(name) FROM customers WHERE subscription IS NULL ORDER BY id LIMIT 10",
    )
    .unwrap();
    assert!(checked.sql.contains("\"public\".\"customers\""));
    assert_eq!(checked.relations.len(), 1);
}
