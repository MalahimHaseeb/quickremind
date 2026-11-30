use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Clone, Serialize)]
pub struct Reminder {
    pub id: i64,
    pub text: String,
    pub due_at: i64,
    pub done: bool,
    pub delivered: bool,
}

fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: row.get(0)?,
        text: row.get(1)?,
        due_at: row.get(2)?,
        done: row.get::<_, i64>(3)? != 0,
        delivered: row.get::<_, i64>(4)? != 0,
    })
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &str) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS reminders (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 text TEXT NOT NULL,
                 due_at INTEGER NOT NULL,
                 done INTEGER NOT NULL DEFAULT 0,
                 delivered INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        let _ = conn.execute(
            "ALTER TABLE reminders ADD COLUMN done INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE reminders ADD COLUMN delivered INTEGER NOT NULL DEFAULT 0",
            [],
        );
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_reminders_pending ON reminders(delivered, due_at);",
        )?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn add(&self, text: &str, due_at: i64) -> rusqlite::Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO reminders (text, due_at) VALUES (?1, ?2)",
            params![text, due_at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn next_due_time(&self) -> rusqlite::Result<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT MIN(due_at) FROM reminders WHERE delivered = 0 AND done = 0")?;
        let value: Option<i64> = stmt.query_row([], |row| row.get(0))?;
        Ok(value)
    }

    pub fn oldest_due(&self, now: i64) -> rusqlite::Result<Option<Reminder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, text, due_at, done, delivered FROM reminders
             WHERE delivered = 0 AND done = 0 AND due_at <= ?1
             ORDER BY due_at ASC, id ASC
             LIMIT 1",
        )?;
        stmt.query_row(params![now], from_row).optional()
    }

    pub fn list(&self) -> rusqlite::Result<Vec<Reminder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, text, due_at, done, delivered FROM reminders ORDER BY due_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], from_row)?;
        rows.collect()
    }

    pub fn mark_delivered(&self, id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE reminders SET delivered = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn set_done(&self, id: i64, done: bool, now: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE reminders
             SET done = ?1,
                 delivered = CASE WHEN ?1 = 0 AND due_at <= ?3 THEN 1 ELSE delivered END
             WHERE id = ?2",
            params![done as i64, id, now],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM reminders WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_range(&self, start: i64, end: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM reminders WHERE due_at >= ?1 AND due_at < ?2",
            params![start, end],
        )?;
        Ok(())
    }

    pub fn clear_all(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM reminders", [])?;
        Ok(())
    }

    pub fn update(&self, id: i64, text: &str, due_at: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE reminders SET text = ?1, due_at = ?2, done = 0, delivered = 0 WHERE id = ?3",
            params![text, due_at, id],
        )?;
        Ok(())
    }

    pub fn compact(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        Ok(())
    }
}