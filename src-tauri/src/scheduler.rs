use crate::db::{Db, Reminder};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const LATE_AFTER_MS: i64 = 60_000;
const GAP_BETWEEN_REMINDERS: Duration = Duration::from_secs(3);
const MAX_SLEEP_MS: u64 = 30_000;

pub async fn run<F, Fut>(db: Db, wake: Arc<Notify>, deliver: F)
where
    F: Fn(Reminder, bool) -> Fut,
    Fut: Future<Output = ()>,
{
    loop {
        let now = now_ms();

        if let Ok(Some(reminder)) = db.oldest_due(now) {
            let missed = now - reminder.due_at > LATE_AFTER_MS;
            let id = reminder.id;
            deliver(reminder, missed).await;
            let _ = db.delete(id);
            tokio::time::sleep(GAP_BETWEEN_REMINDERS).await;
            continue;
        }

        let wait_ms = match db.next_due_time() {
            Ok(Some(due)) => {
                let fresh_now = now_ms();
                // saturating_sub prevents wrap-around if fresh_now > due
                (due.saturating_sub(fresh_now).max(0) as u64).min(MAX_SLEEP_MS)
            }
            _ => MAX_SLEEP_MS,
        };

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
            _ = wake.notified() => {}
        }
    }
}