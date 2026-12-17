//! Repeating tasks. A rule is `{ every, unit, weekdays?, day? }`:
//!   every     1–365
//!   unit      day | week | month | year
//!   weekdays  for week: the days it falls on, 0 = Sunday … 6 = Saturday (empty: the due date's)
//!   day       for month: the day of the month it keeps to (31 → the last day of short months)
//! Dates are YYYY-MM-DD strings; date-only arithmetic, so no time zone can shift a day.

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Map, Value, json};

const UNITS: &[&str] = &["day", "week", "month", "year"];

fn parse(iso: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d").ok()
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).map_or(28, |d| d.day())
}

/// A valid rule from user input, or None for "doesn't repeat"; Err with a sentence for nonsense.
pub fn clean(input: Option<&Value>, due_date: Option<&str>) -> Result<Option<Value>, String> {
    let input = match input {
        None | Some(Value::Null | Value::Bool(false)) => return Ok(None),
        Some(Value::String(s)) if s.is_empty() => return Ok(None),
        Some(v) if v.is_object() || v.is_array() => v,
        Some(_) => return Err("Repeat must be a rule like { every: 1, unit: \"week\" }.".into()),
    };
    let every_raw = input.get("every").filter(|v| !v.is_null()).cloned().unwrap_or(json!(1));
    let every = crate::js::num(Some(&every_raw)).floor();
    if !(1.0..=365.0).contains(&every) {
        return Err("Repeat every 1 to 365 days, weeks, months or years.".into());
    }
    let unit = input.get("unit").and_then(Value::as_str).filter(|u| UNITS.contains(u));
    let Some(unit) = unit else { return Err("Repeat by day, week, month or year.".into()) };
    let mut rule = Map::new();
    rule.insert("every".into(), json!(every as i64));
    rule.insert("unit".into(), json!(unit));
    if unit == "week" {
        if let Some(days) = input.get("weekdays").and_then(Value::as_array) {
            let mut out: Vec<i64> = Vec::new();
            for d in days {
                if let Some(n) = crate::js::int(Some(d)).filter(|n| (0..=6).contains(n)) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            out.sort_unstable();
            if !out.is_empty() {
                rule.insert("weekdays".into(), json!(out));
            }
        }
    }
    if unit == "month" {
        let raw = match input.get("day").filter(|v| !v.is_null()) {
            Some(v) => crate::js::num(Some(v)),
            None => due_date.and_then(|d| d.get(8..10)).map_or(0.0, |s| crate::js::num(Some(&json!(s)))),
        };
        let day = raw.floor();
        if (1.0..=31.0).contains(&day) {
            rule.insert("day".into(), json!(day as i64));
        }
    }
    Ok(Some(Value::Object(rule)))
}

/// The next date after `from` that the rule falls on.
pub fn next(from: &str, rule: &Value) -> Option<String> {
    let d = parse(from)?;
    let n = rule.get("every").and_then(Value::as_i64).unwrap_or(1).max(1);
    let unit = rule.get("unit").and_then(Value::as_str)?;
    Some(match unit {
        "day" => iso(d + Duration::days(n)),
        "week" => {
            let weekdays: Vec<i64> =
                rule.get("weekdays").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
            if weekdays.is_empty() {
                return Some(iso(d + Duration::days(7 * n)));
            }
            // weeks start on Monday; only every n-th week counts, counted from the week of `from`
            let monday = |x: NaiveDate| x - Duration::days(i64::from(x.weekday().num_days_from_monday()));
            let start = monday(d);
            for i in 1..=(7 * n + 7) {
                let c = d + Duration::days(i);
                let weeks = (monday(c) - start).num_days() / 7;
                if weeks % n == 0 && weekdays.contains(&i64::from(c.weekday().num_days_from_sunday())) {
                    return Some(iso(c));
                }
            }
            iso(d + Duration::days(7 * n))
        }
        "month" => {
            let months = i64::from(d.month0()) + n;
            let ty = d.year() + i32::try_from(months.div_euclid(12)).ok()?;
            let tm = u32::try_from(months.rem_euclid(12)).ok()? + 1;
            let want = rule.get("day").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).unwrap_or(d.day());
            let day = want.min(days_in_month(ty, tm));
            iso(NaiveDate::from_ymd_opt(ty, tm, day)?)
        }
        "year" => {
            let ty = d.year() + i32::try_from(n).ok()?;
            let day = d.day().min(days_in_month(ty, d.month()));
            iso(NaiveDate::from_ymd_opt(ty, d.month(), day)?)
        }
        _ => return None,
    })
}

/// The due date of the next copy when a repeating task is done: the next date after its due date, and
/// never one that has already passed (a task done late doesn't come back overdue).
pub fn next_due(due_date: Option<&str>, rule: &Value, today: &str) -> Option<String> {
    let mut d = next(due_date.unwrap_or(today), rule)?;
    if due_date.is_some() {
        for _ in 0..1000 {
            if d.as_str() > today {
                break;
            }
            d = next(&d, rule)?;
        }
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        assert_eq!(clean(Some(&json!({ "every": 2, "unit": "day" })), None).unwrap(), Some(json!({ "every": 2, "unit": "day" })));
        assert_eq!(
            clean(Some(&json!({ "unit": "month" })), Some("2026-01-31")).unwrap(),
            Some(json!({ "every": 1, "unit": "month", "day": 31 }))
        );
        assert!(clean(Some(&json!({ "every": 0, "unit": "day" })), None).is_err());
        assert!(clean(Some(&json!("weekly")), None).is_err());
        assert_eq!(clean(Some(&json!(false)), None).unwrap(), None);
    }

    #[test]
    fn next_dates() {
        let monthly = json!({ "every": 1, "unit": "month", "day": 31 });
        assert_eq!(next("2026-01-31", &monthly).unwrap(), "2026-02-28");
        assert_eq!(next("2026-02-28", &monthly).unwrap(), "2026-03-31");
        assert_eq!(next("2024-02-29", &json!({ "every": 1, "unit": "year" })).unwrap(), "2025-02-28");
        // Mondays and Wednesdays, every week: from Monday 2026-03-02
        let mw = json!({ "every": 1, "unit": "week", "weekdays": [1, 3] });
        assert_eq!(next("2026-03-02", &mw).unwrap(), "2026-03-04");
        assert_eq!(next("2026-03-04", &mw).unwrap(), "2026-03-09");
        // every second week
        let fortnight = json!({ "every": 2, "unit": "week", "weekdays": [1] });
        assert_eq!(next("2026-03-02", &fortnight).unwrap(), "2026-03-16");
    }

    #[test]
    fn late_tasks_dont_come_back_overdue() {
        let daily = json!({ "every": 1, "unit": "day" });
        assert_eq!(next_due(Some("2026-03-01"), &daily, "2026-03-10").unwrap(), "2026-03-11");
        assert_eq!(next_due(None, &daily, "2026-03-10").unwrap(), "2026-03-11");
    }
}
