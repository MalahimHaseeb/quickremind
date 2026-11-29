use rusqlite::{params, Connection};
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Clone, Serialize)]
pub struct Reminder {
    pub id: i64,
    pub text: String,
    pub due_at: i64,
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
                 due_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_reminders_due ON reminders(due_at);",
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
        let mut stmt = conn.prepare("SELECT MIN(due_at) FROM reminders")?;
        let value: Option<i64> = stmt.query_row([], |row| row.get(0))?;
        Ok(value)
    }

    pub fn oldest_due(&self, now: i64) -> rusqlite::Result<Option<Reminder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, text, due_at FROM reminders
             WHERE due_at <= ?1
             ORDER BY due_at ASC, id ASC
             LIMIT 1",
        )?;
        let mut rows = stmt.query(params![now])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Reminder {
                id: row.get(0)?,
                text: row.get(1)?,
                due_at: row.get(2)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn list(&self) -> rusqlite::Result<Vec<Reminder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT id, text, due_at FROM reminders ORDER BY due_at ASC, id ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(Reminder {
                id: row.get(0)?,
                text: row.get(1)?,
                due_at: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn delete(&self, id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM reminders WHERE id = ?1", params![id])?;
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
            "UPDATE reminders SET text = ?1, due_at = ?2 WHERE id = ?3",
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