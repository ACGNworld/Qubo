use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};

fn days_in_month(year: i32, month: u32) -> u32 {
    let next_month_first = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    next_month_first
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

fn add_months(dt: DateTime<Utc>, months: i32) -> Option<DateTime<Utc>> {
    let total_months = dt.year() * 12 + (dt.month() as i32 - 1) + months;
    let new_year = total_months.div_euclid(12);
    let new_month = (total_months.rem_euclid(12) + 1) as u32;
    let max_day = days_in_month(new_year, new_month);
    let new_day = dt.day().min(max_day);
    let date = NaiveDate::from_ymd_opt(new_year, new_month, new_day)?;
    let naive_dt = date.and_hms_milli_opt(
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.timestamp_subsec_millis(),
    )?;
    Some(Utc.from_utc_datetime(&naive_dt))
}

/// Supported rules:
/// - `daily`
/// - `weekly`
/// - `weekly:1,3,5` (1=Monday .. 7=Sunday)
/// - `monthly`
/// - `yearly`
/// - `every_n_days:N` (1 <= N <= 3650)
pub fn is_valid_repeat_rule(rule: &str) -> bool {
    let r = rule.trim();
    if matches!(r, "daily" | "weekly" | "monthly" | "yearly") {
        return true;
    }
    if let Some(days) = r.strip_prefix("weekly:") {
        let nums: Vec<u32> = days
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .filter(|&d| (1..=7).contains(&d))
            .collect();
        return !nums.is_empty();
    }
    if let Some(n_str) = r.strip_prefix("every_n_days:") {
        if let Ok(n) = n_str.trim().parse::<i64>() {
            return (1..=3650).contains(&n);
        }
    }
    false
}

pub fn compute_next_due_at(base_ms: i64, rule: &str) -> Option<i64> {
    let dt = DateTime::from_timestamp_millis(base_ms)?;
    let r = rule.trim();

    if r == "daily" {
        return Some((dt + Duration::days(1)).timestamp_millis());
    }
    if r == "weekly" {
        return Some((dt + Duration::days(7)).timestamp_millis());
    }
    if let Some(days_str) = r.strip_prefix("weekly:") {
        let mut target_days: Vec<u32> = days_str
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .filter(|&d| (1..=7).contains(&d))
            .collect();
        if target_days.is_empty() {
            return None;
        }
        target_days.sort_unstable();
        target_days.dedup();

        let current_wd = dt.weekday().number_from_monday(); // 1..=7
        let delta_days = target_days
            .iter()
            .find(|&&wd| wd > current_wd)
            .map(|&wd| (wd - current_wd) as i64)
            .unwrap_or_else(|| (7 - current_wd + target_days[0]) as i64);

        return Some((dt + Duration::days(delta_days)).timestamp_millis());
    }
    if r == "monthly" {
        return add_months(dt, 1).map(|d| d.timestamp_millis());
    }
    if r == "yearly" {
        return add_months(dt, 12).map(|d| d.timestamp_millis());
    }
    if let Some(n_str) = r.strip_prefix("every_n_days:") {
        let n: i64 = n_str.trim().parse().ok()?;
        if (1..=3650).contains(&n) {
            return Some((dt + Duration::days(n)).timestamp_millis());
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_recurrence_dates_accurately() {
        // 2024-01-31 10:00:00 UTC (leap year)
        let jan31 = Utc.with_ymd_and_hms(2024, 1, 31, 10, 0, 0).unwrap().timestamp_millis();
        let feb29 = compute_next_due_at(jan31, "monthly").unwrap();
        let feb29_dt = DateTime::from_timestamp_millis(feb29).unwrap();
        assert_eq!((feb29_dt.year(), feb29_dt.month(), feb29_dt.day()), (2024, 2, 29));

        // 2024-02-29 + yearly -> 2025-02-28
        let next_year = compute_next_due_at(feb29, "yearly").unwrap();
        let next_year_dt = DateTime::from_timestamp_millis(next_year).unwrap();
        assert_eq!((next_year_dt.year(), next_year_dt.month(), next_year_dt.day()), (2025, 2, 28));

        // Wednesday 2026-12-02 (wd=3), weekly:1,5 -> Friday 2026-12-04 (wd=5)
        let wed = Utc.with_ymd_and_hms(2026, 12, 2, 9, 0, 0).unwrap().timestamp_millis();
        let fri = compute_next_due_at(wed, "weekly:1,5").unwrap();
        let fri_dt = DateTime::from_timestamp_millis(fri).unwrap();
        assert_eq!((fri_dt.year(), fri_dt.month(), fri_dt.day()), (2026, 12, 4));

        // every_n_days:3
        let plus3 = compute_next_due_at(wed, "every_n_days:3").unwrap();
        assert_eq!(plus3 - wed, 3 * 86_400_000);
    }
}
