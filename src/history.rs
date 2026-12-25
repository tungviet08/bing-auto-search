use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[repr(C)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyPointsEntry {
    pub date: String,
    pub start_points: u64,
    pub end_points: u64,
    pub earned: i64,
}

fn local_time() -> SystemTimeWin {
    let mut st = SystemTimeWin {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    st
}

/// Writes `content` to a sibling `.tmp` file then renames it into place so crashes never truncate data.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)
}

/// Returns today's local date formatted as `YYYY-MM-DD`.
pub fn local_date_string() -> String {
    let st = local_time();
    format!("{:04}-{:02}-{:02}", st.year, st.month, st.day)
}

/// Returns current local time formatted as `HH:MM`.
pub fn local_hhmm_string() -> String {
    let st = local_time();
    format!("{:02}:{:02}", st.hour, st.minute)
}

/// Parses a formatted points string like `"12,345"` or `"12.345"` into `u64`.
pub fn parse_points_u64(raw: &str) -> Option<u64> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

/// Loads saved daily points history sorted newest-first.
pub fn load_history(path: &Path) -> Vec<DailyPointsEntry> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut list: Vec<DailyPointsEntry> = serde_json::from_str(&content).unwrap_or_default();
    list.sort_by(|a, b| b.date.cmp(&a.date));
    list
}

/// Records total points and optionally today's exact earned points reported by Rewards.
pub fn record_points_with_today(
    path: &Path,
    total_points: u64,
    today_earned: Option<u64>,
) -> Vec<DailyPointsEntry> {
    let today = local_date_string();
    let mut list = load_history(path);

    if let Some(entry) = list.iter_mut().find(|e| e.date == today) {
        entry.end_points = total_points;
        if let Some(t) = today_earned {
            entry.start_points = total_points.saturating_sub(t);
            entry.earned = t as i64;
        } else {
            if total_points < entry.start_points {
                entry.start_points = total_points;
            }
            entry.earned = (entry.end_points as i64 - entry.start_points as i64).max(0);
        }
    } else {
        let (start, earned) = if let Some(t) = today_earned {
            (total_points.saturating_sub(t), t as i64)
        } else {
            let prev_end = list.first().map(|e| e.end_points).unwrap_or(total_points);
            let s = if total_points >= prev_end {
                prev_end
            } else {
                total_points
            };
            (s, (total_points as i64 - s as i64).max(0))
        };
        list.insert(
            0,
            DailyPointsEntry {
                date: today,
                start_points: start,
                end_points: total_points,
                earned,
            },
        );
    }

    list.sort_by(|a, b| b.date.cmp(&a.date));
    list.truncate(90);

    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = write_atomic(path, &json);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_points_handles_separators_and_empty() {
        assert_eq!(parse_points_u64("12,345"), Some(12345));
        assert_eq!(parse_points_u64("10.351 pts"), Some(10351));
        assert_eq!(parse_points_u64("  "), None);
    }

    #[test]
    fn record_points_persists_today_earned() {
        let path = std::env::temp_dir().join(format!("bing_hist_test_{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let list = record_points_with_today(&path, 5000, Some(533));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].end_points, 5000);
        assert_eq!(list[0].start_points, 4467);
        assert_eq!(list[0].earned, 533);
        let _ = fs::remove_file(&path);
    }
}
