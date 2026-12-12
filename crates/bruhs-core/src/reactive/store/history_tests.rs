use super::*;

#[test]
fn history_upgrade_streams_the_latest_page_including_timestamp_ties() {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("history.sqlite");
    {
        let (db, _owner) = open(&path).unwrap();
        db.execute_batch(
            "DROP INDEX reactive_events_created;
             DROP INDEX reactive_runs_created;
             INSERT INTO reactive_events VALUES ('a','s','1','1',1),('b','s','2','2',2),('c','s','3','3',2);
             INSERT INTO reactive_runs VALUES
                ('a','x',NULL,NULL,'completed',1,0,'1'),
                ('b','x',NULL,NULL,'completed',2,0,'2'),
                ('c','x',NULL,NULL,'failed',2,0,'3'),
                ('d','x',NULL,NULL,'queued',3,0,'4');",
        )
        .unwrap();
    }
    let (db, _owner) = open(&path).unwrap();
    for sql in [RECENT_EVENTS, TERMINAL_RUNS] {
        let mut query = db.prepare(sql).unwrap();
        let page = query
            .query_map([2], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(page, ["3", "2"]);
        let mut explain = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let plan = explain
            .query_map([2], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            !plan.iter().any(|step| step.contains("TEMP B-TREE")),
            "{plan:?}"
        );
    }
}
