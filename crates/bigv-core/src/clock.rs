use chrono::{DateTime, Local};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn local(ms: u64) -> DateTime<Local> {
    DateTime::from(UNIX_EPOCH + std::time::Duration::from_millis(ms))
}

/// 时间线用的短时间，例如 `20:41`。
pub fn time_label(ms: u64) -> String {
    local(ms).format("%H:%M").to_string()
}

/// 场次名称，例如 `12-23 20:41`。
pub fn session_label(ms: u64) -> String {
    local(ms).format("%m-%d %H:%M").to_string()
}

/// 跨场次的记录用带日期的时间，例如 `12-23 20:41:13`。
pub fn date_time_label(ms: u64) -> String {
    local(ms).format("%m-%d %H:%M:%S").to_string()
}

/// `1:02:03` 或 `02:03`。
pub fn duration_label(ms: u64) -> String {
    let total = ms / 1_000;
    let (hours, minutes, seconds) = (total / 3_600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}
