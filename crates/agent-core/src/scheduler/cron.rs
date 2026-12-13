use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration, Timelike, Utc};

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    minutes: BTreeSet<u32>,
    hours: BTreeSet<u32>,
    days_of_month: BTreeSet<u32>,
    months: BTreeSet<u32>,
    days_of_week: BTreeSet<u32>,
}

impl CronSchedule {
    pub fn parse(expr: &str) -> Result<Self, CoreError> {
        let parts: Vec<&str> = expr.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(CoreError::InvalidConfig(format!(
                "cron expression `{expr}` must have exactly 5 fields (min hour dom month dow)"
            )));
        }
        let minutes = parse_field(parts[0], 0, 59, false)?;
        let hours = parse_field(parts[1], 0, 23, false)?;
        let days_of_month = parse_field(parts[2], 1, 31, false)?;
        let months = parse_field(parts[3], 1, 12, false)?;
        let days_of_week = parse_field(parts[4], 0, 7, true)?;

        Ok(Self {
            minutes,
            hours,
            days_of_month,
            months,
            days_of_week,
        })
    }

    pub fn matches(&self, dt: DateTime<Utc>) -> bool {
        let dow = dt.weekday().num_days_from_sunday();
        self.minutes.contains(&dt.minute())
            && self.hours.contains(&dt.hour())
            && self.days_of_month.contains(&dt.day())
            && self.months.contains(&dt.month())
            && self.days_of_week.contains(&dow)
    }

    pub fn next_fire_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let start = (after + Duration::minutes(1))
            .with_second(0)?
            .with_nanosecond(0)?;
        let mut cursor = start;
        let max_steps = 366 * 24 * 60;
        for _ in 0..max_steps {
            if !self.months.contains(&cursor.month()) {
                cursor += Duration::days(1);
                cursor = cursor.with_hour(0)?.with_minute(0)?;
                continue;
            }
            if !self.days_of_month.contains(&cursor.day())
                || !self
                    .days_of_week
                    .contains(&cursor.weekday().num_days_from_sunday())
            {
                cursor += Duration::days(1);
                cursor = cursor.with_hour(0)?.with_minute(0)?;
                continue;
            }
            if !self.hours.contains(&cursor.hour()) {
                cursor += Duration::hours(1);
                cursor = cursor.with_minute(0)?;
                continue;
            }
            if self.minutes.contains(&cursor.minute()) {
                return Some(cursor);
            }
            cursor += Duration::minutes(1);
        }
        None
    }
}

fn parse_field(
    field: &str,
    min: u32,
    max: u32,
    wrap_sunday: bool,
) -> Result<BTreeSet<u32>, CoreError> {
    let mut values = BTreeSet::new();
    for part in field.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(CoreError::InvalidConfig(format!(
                "empty token in cron field `{field}`"
            )));
        }
        let (range_part, step) = if let Some((left, right)) = part.split_once('/') {
            let step: u32 = right.parse().map_err(|_| {
                CoreError::InvalidConfig(format!("invalid cron step `{right}` in `{field}`"))
            })?;
            if step == 0 {
                return Err(CoreError::InvalidConfig(format!(
                    "cron step cannot be 0 in `{field}`"
                )));
            }
            (left, step)
        } else {
            (part, 1)
        };

        let (start, end) = if range_part == "*" {
            (min, if wrap_sunday { 6 } else { max })
        } else if let Some((a, b)) = range_part.split_once('-') {
            let a = parse_num(a, min, max, field)?;
            let b = parse_num(b, min, max, field)?;
            if a > b {
                return Err(CoreError::InvalidConfig(format!(
                    "invalid cron range `{range_part}` in `{field}`"
                )));
            }
            (a, b)
        } else {
            let n = parse_num(range_part, min, max, field)?;
            (n, n)
        };

        let mut cur = start;
        while cur <= end {
            let normalized = if wrap_sunday && cur == 7 { 0 } else { cur };
            values.insert(normalized);
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    if values.is_empty() {
        return Err(CoreError::InvalidConfig(format!(
            "cron field `{field}` matched no values"
        )));
    }
    Ok(values)
}

fn parse_num(raw: &str, min: u32, max: u32, field: &str) -> Result<u32, CoreError> {
    let n: u32 = raw.parse().map_err(|_| {
        CoreError::InvalidConfig(format!("invalid cron number `{raw}` in `{field}`"))
    })?;
    if n < min || n > max {
        return Err(CoreError::InvalidConfig(format!(
            "cron value {n} out of range {min}..={max} in `{field}`"
        )));
    }
    Ok(n)
}
