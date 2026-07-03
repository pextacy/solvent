//! Cron parsing shared by the schedule endpoint and the scheduler worker.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use cron::Schedule;

use crate::error::{AppError, AppResult};

/// Validate a 6-field cron expression and return the next fire time strictly
/// after `after`. Used when an operator sets a schedule.
pub fn next_fire(expr: &str, after: DateTime<Utc>) -> AppResult<DateTime<Utc>> {
    let schedule = Schedule::from_str(expr)
        .map_err(|e| AppError::BadRequest(format!("invalid cron expression: {e}")))?;
    schedule
        .after(&after)
        .next()
        .ok_or_else(|| AppError::BadRequest("cron expression never fires".into()))
}

/// Like [`next_fire`] but for worker use where the expression is already trusted;
/// returns `None` on any parse/scheduling failure instead of an `AppError`.
pub fn next_fire_opt(expr: &str, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    Schedule::from_str(expr)
        .ok()
        .and_then(|s| s.after(&after).next())
}
