use crate::model::{ArchivedEpoch, TriadRecord, TriadStatus};
use crate::{Result, TelostateError};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::path::Path;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS telostate_triads (
    telos_id TEXT PRIMARY KEY,
    status TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    origin_json TEXT NOT NULL,
    working_json TEXT NOT NULL,
    telos_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_telostate_triads_status
    ON telostate_triads (status);

CREATE TABLE IF NOT EXISTS telostate_epoch_archives (
    telos_id TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    origin_json TEXT NOT NULL,
    working_json TEXT NOT NULL,
    telos_json TEXT NOT NULL,
    PRIMARY KEY (telos_id, epoch),
    FOREIGN KEY (telos_id) REFERENCES telostate_triads(telos_id) ON DELETE CASCADE
);
"#;

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self { conn })
    }

    pub fn with_immediate_tx<T>(
        &mut self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn get_triad(&self, telos_id: &str) -> Result<TriadRecord> {
        read_triad(&self.conn, telos_id)?
            .ok_or_else(|| TelostateError::NotFound(format!("triad {telos_id}")))
    }

    pub fn list_archives(&self, telos_id: &str) -> Result<Vec<ArchivedEpoch>> {
        let mut stmt = self.conn.prepare(
            "SELECT telos_id, epoch, origin_json, working_json, telos_json
             FROM telostate_epoch_archives
             WHERE telos_id = ?1
             ORDER BY epoch ASC",
        )?;
        let rows = stmt.query_map(params![telos_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, ep, oj, wj, tj) = item?;
            out.push(ArchivedEpoch {
                telos_id: id,
                epoch: ep,
                origin: serde_json::from_str(&oj)?,
                final_working: serde_json::from_str(&wj)?,
                telos_snapshot: serde_json::from_str(&tj)?,
            });
        }
        Ok(out)
    }
}

pub(crate) fn read_triad(conn: &Connection, telos_id: &str) -> Result<Option<TriadRecord>> {
    let raw = conn
        .query_row(
            "SELECT telos_id, status, origin_json, working_json, telos_json
             FROM telostate_triads WHERE telos_id = ?1",
            params![telos_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((id, status_str, oj, wj, tj)) = raw else {
        return Ok(None);
    };
    Ok(Some(TriadRecord {
        telos_id: id,
        status: TriadStatus::parse(&status_str)?,
        origin: serde_json::from_str(&oj)?,
        working: serde_json::from_str(&wj)?,
        telos: serde_json::from_str(&tj)?,
    }))
}

pub(crate) fn upsert_triad(tx: &Transaction<'_>, rec: &TriadRecord) -> Result<()> {
    let oj = serde_json::to_string(&rec.origin)?;
    let wj = serde_json::to_string(&rec.working)?;
    let tj = serde_json::to_string(&rec.telos)?;
    tx.execute(
        "INSERT INTO telostate_triads (telos_id, status, epoch, origin_json, working_json, telos_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(telos_id) DO UPDATE SET
            status = excluded.status,
            epoch = excluded.epoch,
            origin_json = excluded.origin_json,
            working_json = excluded.working_json,
            telos_json = excluded.telos_json",
        params![rec.telos_id, rec.status.as_str(), rec.origin.epoch, oj, wj, tj],
    )?;
    Ok(())
}

pub(crate) fn insert_epoch_archive(tx: &Transaction<'_>, arch: &ArchivedEpoch) -> Result<()> {
    let oj = serde_json::to_string(&arch.origin)?;
    let wj = serde_json::to_string(&arch.final_working)?;
    let tj = serde_json::to_string(&arch.telos_snapshot)?;
    tx.execute(
        "INSERT INTO telostate_epoch_archives (telos_id, epoch, origin_json, working_json, telos_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![arch.telos_id, arch.epoch, oj, wj, tj],
    )?;
    Ok(())
}
