//! Input checks for Tick's routes. Each fails with a 400 (or 404) and a sentence the page shows as it is.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::js;

static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$").expect("valid regex"));
static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").expect("valid regex"));
static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").expect("valid regex"));
static ICON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9-]{1,32}$").expect("valid regex"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));

fn bad(msg: impl Into<String>) -> AppError {
    AppError::bad(msg)
}

/// Text on one line: runs of white space become one space.
pub fn text(v: Option<&Value>, field: &str, max: usize, required: bool) -> AppResult<String> {
    let s = SPACES.replace_all(&js::string(v), " ").trim().to_owned();
    if required && s.is_empty() {
        return Err(bad(format!("{field} can’t be empty.")));
    }
    if s.chars().count() > max {
        return Err(bad(format!("{field} can be at most {max} characters.")));
    }
    Ok(s)
}

/// Notes keep their line breaks.
pub fn notes(v: Option<&Value>) -> AppResult<String> {
    let s = js::string(v).replace("\r\n", "\n").replace('\r', "\n").trim().to_owned();
    if s.chars().count() > 20_000 {
        return Err(bad("Notes can be at most 20,000 characters."));
    }
    Ok(s)
}

pub fn date(v: Option<&Value>, field: &str) -> AppResult<Option<String>> {
    if v.is_none_or(|v| v.is_null() || v.as_str() == Some("")) {
        return Ok(None);
    }
    let s = js::string(v);
    if !DATE.is_match(&s) {
        return Err(bad(format!("{field} must be a date like 2026-03-07.")));
    }
    Ok(Some(s))
}

pub fn time(v: Option<&Value>) -> AppResult<Option<String>> {
    if v.is_none_or(|v| v.is_null() || v.as_str() == Some("")) {
        return Ok(None);
    }
    let s = js::string(v);
    if !TIME.is_match(&s) {
        return Err(bad("The time must be like 09:30."));
    }
    Ok(Some(s))
}

pub fn color(v: Option<&Value>) -> AppResult<String> {
    let s = js::string(v);
    if !COLOR.is_match(&s) {
        return Err(bad("Pick a colour like #8b5cf6."));
    }
    Ok(s.to_lowercase())
}

pub fn icon(v: Option<&Value>) -> AppResult<String> {
    let s = if js::nullish(v) { "list".to_owned() } else { js::string(v) };
    if !ICON.is_match(&s) {
        return Err(bad("Unknown icon."));
    }
    Ok(s)
}

/// Tags: trimmed, without "#", at most 20 of 40 characters each, no duplicates.
pub fn tags(v: Option<&Value>) -> AppResult<Vec<String>> {
    let Some(list) = v.and_then(Value::as_array) else { return Err(bad("Tags must be a list.")) };
    let mut out: Vec<String> = Vec::new();
    for t in list {
        let raw = js::string(Some(t));
        let s = SPACES.replace_all(raw.trim_start_matches('#'), "-");
        let s = crate::util::take_chars(s.trim(), 40);
        if !s.is_empty() && !out.iter().any(|o| o.to_lowercase() == s.to_lowercase()) {
            out.push(s);
        }
    }
    if out.len() > 20 {
        return Err(bad("A task can have at most 20 tags."));
    }
    Ok(out)
}

/// Checklist items: [{ text, done }], at most 200.
pub fn checklist(v: Option<&Value>) -> AppResult<Vec<(String, bool)>> {
    let Some(list) = v.and_then(Value::as_array) else { return Err(bad("The checklist must be a list.")) };
    if list.len() > 200 {
        return Err(bad("A checklist can have at most 200 items."));
    }
    let mut out = Vec::new();
    for i in list {
        let t = text(i.get("text"), "A checklist item", 500, false)?;
        if !t.is_empty() {
            out.push((t, js::truthy(i.get("done"))));
        }
    }
    Ok(out)
}

pub fn priority(v: Option<&Value>) -> AppResult<i64> {
    js::int(v).filter(|n| (0..=3).contains(n)).ok_or_else(|| bad("Priority is 0 (none) to 3 (high)."))
}

pub fn status(v: Option<&Value>) -> AppResult<&'static str> {
    // 'doing' (in progress, gone since Tick 1.1) still comes from older pages and AI apps: it means to do
    match v.and_then(Value::as_str) {
        Some("doing" | "todo") => Ok("todo"),
        Some("done") => Ok("done"),
        _ => Err(bad("Status is todo or done.")),
    }
}

pub fn rule(v: Option<&Value>, due: Option<&str>) -> AppResult<Option<Value>> {
    super::repeat::clean(v, due).map_err(bad)
}

/// An id from the path or the body; anything else is "not found".
pub fn id(v: Option<&Value>) -> AppResult<i64> {
    js::int(v).filter(|n| *n > 0).ok_or_else(|| AppError::not_found("Not found"))
}

pub fn id_str(s: &str) -> AppResult<i64> {
    id(Some(&Value::String(s.to_owned())))
}
