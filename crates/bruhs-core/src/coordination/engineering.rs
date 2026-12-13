//! Read-only summaries from a developer-selected local engineering ledger.
//! The caller chooses the ledger at launch. Requests never carry paths or commands.
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct EngineeringRun {
    pub id: String,
    pub kind: String,
    pub finished: i64,
    pub revision: String,
    pub pending: String,
    pub status: String,
    pub summary: String,
}

pub fn engineering_runs(path: &Path) -> rusqlite::Result<Vec<EngineeringRun>> {
    if !path
        .try_exists()
        .map_err(|_| rusqlite::Error::InvalidPath(path.into()))?
    {
        return Ok(Vec::new());
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    let mut statement = db.prepare(
        "SELECT substr(id,1,80),substr(kind,1,30),finished,substr(revision,1,12),
                substr(pending,1,12),substr(status,1,20),substr(summary,1,1600)
         FROM runs ORDER BY rowid DESC LIMIT 30",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(EngineeringRun {
            id: row.get(0)?,
            kind: row.get(1)?,
            finished: row.get(2)?,
            revision: row.get(3)?,
            pending: row.get(4)?,
            status: row.get(5)?,
            summary: row.get(6)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_runs_are_bounded_and_missing_history_is_not_created() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("test.sqlite3");
        assert!(engineering_runs(&path).unwrap().is_empty());
        assert!(!path.exists());
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE runs(id, kind, finished, revision, pending, status, summary);
            WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<35)
            INSERT INTO runs SELECT 'test-'||i,'check',i,'rev','hash','passed','ok' FROM n;",
        )
        .unwrap();
        let runs = engineering_runs(&path).unwrap();
        assert_eq!(runs.len(), 30);
        assert_eq!(runs[0].id, "test-35");
        assert_eq!(runs[29].finished, 6);
    }
}
