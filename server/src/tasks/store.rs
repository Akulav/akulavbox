//! Tick's data: every query is scoped to the account (user_id = the AkulavBox account id).

use std::collections::HashMap;

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params, params_from_iter};
use serde_json::{Map, Value, json};

use super::groups::own_group;
use super::validate as v;
use crate::db::{all, marks, one, run, scalar};
use crate::error::{AppError, AppResult};

const MAX_OPEN: i64 = 5000;

fn now() -> String {
    crate::util::sqlite_now()
}

fn shape(t: &Value, tags: &HashMap<i64, Vec<Value>>, items: &HashMap<i64, Vec<Value>>) -> Value {
    let id = t["id"].as_i64().unwrap_or(0);
    let repeat = t["repeat"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()).unwrap_or(Value::Null);
    json!({
        "id": id,
        "listId": t["list_id"],
        "title": t["title"],
        "notes": t["notes"],
        "status": t["status"],
        "priority": t["priority"],
        "flagged": t["flagged"].as_i64().unwrap_or(0) != 0,
        "dueDate": t["due_date"],
        "dueTime": t["due_time"],
        "repeat": repeat,
        "position": t["position"],
        "createdAt": t["created_at"],
        "updatedAt": t["updated_at"],
        "completedAt": t["completed_at"],
        "tags": tags.get(&id).cloned().unwrap_or_default(),
        "checklist": items.get(&id).cloned().unwrap_or_default(),
    })
}

/// Tasks with their tags and checklists, fetched in two queries per 500.
fn with_details(c: &Connection, rows: &[Value]) -> AppResult<Vec<Value>> {
    let mut out = Vec::with_capacity(rows.len());
    for chunk in rows.chunks(500) {
        let ids: Vec<Sql> = chunk.iter().map(|r| Sql::Integer(r["id"].as_i64().unwrap_or(0))).collect();
        let m = marks(ids.len());
        let mut tags: HashMap<i64, Vec<Value>> = HashMap::new();
        for r in all(c, &format!("SELECT task_id, tag FROM task_tags WHERE task_id IN ({m}) ORDER BY tag"), params_from_iter(ids.iter()))? {
            tags.entry(r["task_id"].as_i64().unwrap_or(0)).or_default().push(r["tag"].clone());
        }
        let mut items: HashMap<i64, Vec<Value>> = HashMap::new();
        for r in all(
            c,
            &format!("SELECT id, task_id, text, done FROM checklist WHERE task_id IN ({m}) ORDER BY position, id"),
            params_from_iter(ids.iter()),
        )? {
            items
                .entry(r["task_id"].as_i64().unwrap_or(0))
                .or_default()
                .push(json!({ "id": r["id"], "text": r["text"], "done": r["done"].as_i64().unwrap_or(0) != 0 }));
        }
        out.extend(chunk.iter().map(|t| shape(t, &tags, &items)));
    }
    Ok(out)
}

/// Every open task: the page sorts, groups and counts them itself.
pub fn open_tasks(c: &Connection, uid: &str) -> AppResult<Vec<Value>> {
    let rows =
        all(c, &format!("SELECT * FROM tasks WHERE user_id = ? AND status != 'done' ORDER BY position, id LIMIT {MAX_OPEN}"), [uid])?;
    with_details(c, &rows)
}

/// Done tasks, newest first; or those due between from and to.
pub fn done_tasks(c: &Connection, uid: &str, q: &HashMap<String, String>) -> AppResult<Value> {
    let mut wh = vec!["user_id = ?".to_owned(), "status = 'done'".to_owned()];
    let mut args: Vec<Sql> = vec![Sql::Text(uid.to_owned())];
    match q.get("listId").map(String::as_str) {
        Some("inbox") => wh.push("list_id IS NULL".into()),
        Some(l) if !l.is_empty() => {
            wh.push("list_id = ?".into());
            args.push(Sql::Integer(v::id_str(l)?));
        }
        _ => {}
    }
    if let Some(g) = q.get("groupId").filter(|s| !s.is_empty()) {
        wh.push("list_id IN (SELECT id FROM lists WHERE group_id = ?)".into());
        args.push(Sql::Integer(v::id_str(g)?));
    }
    if let Some(from) = q.get("from").filter(|s| !s.is_empty()) {
        wh.push("due_date >= ?".into());
        args.push(Sql::Text(v::date(Some(&json!(from)), "From")?.unwrap_or_default()));
    }
    if let Some(to) = q.get("to").filter(|s| !s.is_empty()) {
        wh.push("due_date <= ?".into());
        args.push(Sql::Text(v::date(Some(&json!(to)), "To")?.unwrap_or_default()));
    }
    let w = wh.join(" AND ");
    let total: i64 = scalar(c, &format!("SELECT COUNT(*) FROM tasks WHERE {w}"), params_from_iter(args.iter()))?.unwrap_or(0);
    let num = |k: &str, d: f64| q.get(k).map_or(d, |s| crate::js::num(Some(&json!(s))));
    let lim = {
        let n = num("limit", 50.0);
        if n.is_nan() || n == 0.0 { 50.0 } else { n }
    }
    .clamp(1.0, 500.0) as i64;
    let off = {
        let n = num("offset", 0.0);
        if n.is_nan() { 0.0 } else { n }
    }
    .max(0.0) as i64;
    let rows = all(
        c,
        &format!("SELECT * FROM tasks WHERE {w} ORDER BY completed_at DESC, id DESC LIMIT {lim} OFFSET {off}"),
        params_from_iter(args.iter()),
    )?;
    Ok(json!({ "total": total, "items": with_details(c, &rows)? }))
}

fn row_of(c: &Connection, uid: &str, id: i64) -> AppResult<Value> {
    one(c, "SELECT * FROM tasks WHERE id = ? AND user_id = ?", params![id, uid])?
        .ok_or_else(|| AppError::not_found("That task doesn’t exist any more."))
}

pub fn task_of(c: &Connection, uid: &str, id: i64) -> AppResult<Value> {
    let row = row_of(c, uid, id)?;
    Ok(with_details(c, &[row])?.remove(0))
}

fn own_list(c: &Connection, uid: &str, list: Option<&Value>) -> AppResult<Option<i64>> {
    if list.is_none_or(|l| l.is_null() || l.as_str() == Some("")) {
        return Ok(None);
    }
    let id = v::id(list)?;
    if scalar::<i64>(c, "SELECT 1 FROM lists WHERE id = ? AND user_id = ?", params![id, uid])?.is_none() {
        return Err(AppError::bad("That list doesn’t exist any more."));
    }
    Ok(Some(id))
}

fn set_tags(c: &Connection, task_id: i64, tags: &[String]) -> AppResult<()> {
    run(c, "DELETE FROM task_tags WHERE task_id = ?", [task_id])?;
    for t in tags {
        run(c, "INSERT OR IGNORE INTO task_tags (task_id, tag) VALUES (?, ?)", params![task_id, t])?;
    }
    Ok(())
}

fn set_checklist(c: &Connection, task_id: i64, items: &[(String, bool)]) -> AppResult<()> {
    run(c, "DELETE FROM checklist WHERE task_id = ?", [task_id])?;
    for (n, (text, done)) in items.iter().enumerate() {
        run(
            c,
            "INSERT INTO checklist (task_id, text, done, position) VALUES (?, ?, ?, ?)",
            params![task_id, text, i64::from(*done), i64::try_from(n).unwrap_or(0)],
        )?;
    }
    Ok(())
}

/// The columns a change sets, in order, with their values.
struct Fields {
    cols: Vec<(&'static str, Sql)>,
    tags: Option<Vec<String>>,
    checklist: Option<Vec<(String, bool)>>,
}

impl Fields {
    fn get(&self, k: &str) -> Option<&Sql> {
        self.cols.iter().find(|(n, _)| *n == k).map(|(_, v)| v)
    }
    fn set(&mut self, k: &'static str, val: Sql) {
        match self.cols.iter_mut().find(|(n, _)| *n == k) {
            Some(slot) => slot.1 = val,
            None => self.cols.push((k, val)),
        }
    }
}

fn opt_text(s: Option<String>) -> Sql {
    s.map_or(Sql::Null, Sql::Text)
}

/// The fields of a task from input; `base` is the task as it is, for a change.
fn fields(c: &Connection, uid: &str, body: &Map<String, Value>, base: Option<&Value>) -> AppResult<Fields> {
    let has = |k: &str| body.contains_key(k);
    let mut f = Fields { cols: Vec::new(), tags: None, checklist: None };
    if base.is_none() || has("title") {
        f.set("title", Sql::Text(v::text(body.get("title"), "The title", 500, true)?));
    }
    if has("notes") {
        f.set("notes", Sql::Text(v::notes(body.get("notes"))?));
    }
    if has("listId") {
        f.set("list_id", own_list(c, uid, body.get("listId"))?.map_or(Sql::Null, Sql::Integer));
    }
    if has("priority") {
        f.set("priority", Sql::Integer(v::priority(body.get("priority"))?));
    }
    if has("flagged") {
        f.set("flagged", Sql::Integer(i64::from(crate::js::truthy(body.get("flagged")))));
    }
    if has("status") {
        f.set("status", Sql::Text(v::status(body.get("status"))?.to_owned()));
    }
    let mut due_cleared = false;
    if has("dueDate") {
        let d = v::date(body.get("dueDate"), "The due date")?;
        due_cleared = d.is_none();
        f.set("due_date", opt_text(d));
    }
    if has("dueTime") {
        f.set("due_time", opt_text(v::time(body.get("dueTime"))?));
    }
    let due: Option<String> = if has("dueDate") {
        match f.get("due_date") {
            Some(Sql::Text(s)) => Some(s.clone()),
            _ => None,
        }
    } else {
        base.and_then(|b| b["due_date"].as_str().map(str::to_owned))
    };
    if has("repeat") {
        let rule = v::rule(body.get("repeat"), due.as_deref())?;
        f.set("repeat", rule.map_or(Sql::Null, |r| Sql::Text(r.to_string())));
    }
    if due_cleared {
        f.set("due_time", Sql::Null); // a time needs a day
    }
    if has("tags") {
        f.tags = Some(v::tags(body.get("tags"))?);
    }
    if has("checklist") {
        f.checklist = Some(v::checklist(body.get("checklist"))?);
    }
    Ok(f)
}

fn col<'a>(f: &'a Fields, k: &str) -> Option<&'a Sql> {
    f.get(k)
}

fn sql_or(v: Option<&Sql>, d: Sql) -> Sql {
    v.cloned().unwrap_or(d)
}

pub fn create_task(c: &Connection, uid: &str, body: &Map<String, Value>) -> AppResult<Value> {
    let f = fields(c, uid, body, None)?;
    let open: i64 = scalar(c, "SELECT COUNT(*) FROM tasks WHERE user_id = ? AND status != 'done'", [uid])?.unwrap_or(0);
    if open >= MAX_OPEN {
        return Err(AppError::bad(format!("You have {MAX_OPEN} open tasks, the most Tick keeps. Finish or delete some first.")));
    }
    // new tasks go to the top of their list
    let top: Option<f64> = scalar(c, "SELECT MIN(position) FROM tasks WHERE user_id = ?", [uid])?.flatten();
    let status = match col(&f, "status") {
        Some(Sql::Text(s)) => s.clone(),
        _ => "todo".to_owned(),
    };
    let completed = if status == "done" { Sql::Text(now()) } else { Sql::Null };
    c.execute(
        "INSERT INTO tasks (user_id, list_id, title, notes, status, priority, flagged, due_date, due_time, repeat, position, completed_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params_from_iter([
            Sql::Text(uid.to_owned()),
            sql_or(col(&f, "list_id"), Sql::Null),
            sql_or(col(&f, "title"), Sql::Text(String::new())),
            sql_or(col(&f, "notes"), Sql::Text(String::new())),
            Sql::Text(status),
            sql_or(col(&f, "priority"), Sql::Integer(0)),
            sql_or(col(&f, "flagged"), Sql::Integer(0)),
            sql_or(col(&f, "due_date"), Sql::Null),
            sql_or(col(&f, "due_time"), Sql::Null),
            sql_or(col(&f, "repeat"), Sql::Null),
            Sql::Real(top.unwrap_or(1.0) - 1.0),
            completed,
        ]),
    )?;
    let id = c.last_insert_rowid();
    if let Some(t) = &f.tags {
        set_tags(c, id, t)?;
    }
    if let Some(l) = &f.checklist {
        set_checklist(c, id, l)?;
    }
    task_of(c, uid, id)
}

/// Changes a task. Marking a repeating task done also creates its next copy (same list, tags and
/// checklist, unticked), returned as `next`. `undoNext` (the id of such a copy) with a reopen takes
/// that copy back again, for Undo.
pub fn update_task(c: &Connection, uid: &str, id: i64, body: &Map<String, Value>, today: &str) -> AppResult<Value> {
    let base = row_of(c, uid, id)?;
    let base_id = base["id"].as_i64().unwrap_or(0);
    let mut f = fields(c, uid, body, Some(&base))?;
    let base_status = base["status"].as_str().unwrap_or("todo");
    let new_status = match col(&f, "status") {
        Some(Sql::Text(s)) => Some(s.clone()),
        _ => None,
    };
    let mut next = None;
    if new_status.as_deref() == Some("done") && base_status != "done" {
        f.set("completed_at", Sql::Text(now()));
        let rule = match col(&f, "repeat") {
            Some(Sql::Text(s)) => serde_json::from_str::<Value>(s).ok(),
            Some(_) => None,
            None => base["repeat"].as_str().and_then(|s| serde_json::from_str(s).ok()),
        };
        if let Some(rule) = rule {
            next = Some(spawn_next(c, &base, &f, &rule, today)?);
        }
    } else if new_status.as_deref().is_some_and(|s| s != "done") && base_status == "done" {
        f.set("completed_at", Sql::Null);
        if crate::js::truthy(body.get("undoNext")) {
            let undo = v::id(body.get("undoNext"))?;
            run(c, "DELETE FROM tasks WHERE id = ? AND user_id = ? AND status != 'done'", params![undo, uid])?;
        }
    }
    if f.cols.is_empty() {
        run(c, "UPDATE tasks SET updated_at = ? WHERE id = ?", params![now(), base_id])?;
    } else {
        let set: Vec<String> = f.cols.iter().map(|(k, _)| format!("{k} = ?")).collect();
        let mut args: Vec<Sql> = f.cols.iter().map(|(_, v)| v.clone()).collect();
        args.extend([Sql::Text(now()), Sql::Integer(base_id), Sql::Text(uid.to_owned())]);
        c.execute(&format!("UPDATE tasks SET {}, updated_at = ? WHERE id = ? AND user_id = ?", set.join(", ")), params_from_iter(args))?;
    }
    if let Some(t) = &f.tags {
        set_tags(c, base_id, t)?;
    }
    if let Some(l) = &f.checklist {
        set_checklist(c, base_id, l)?;
    }
    let next = match next {
        Some(n) => task_of(c, uid, n)?,
        None => Value::Null,
    };
    Ok(json!({ "task": task_of(c, uid, base_id)?, "next": next }))
}

fn spawn_next(c: &Connection, base: &Value, f: &Fields, rule: &Value, today: &str) -> AppResult<i64> {
    // the task as it will be: the change over the row
    let pick = |k: &'static str| -> Sql {
        f.get(k).cloned().unwrap_or_else(|| match &base[k] {
            Value::Null => Sql::Null,
            Value::String(s) => Sql::Text(s.clone()),
            Value::Number(n) => n.as_i64().map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
            other => Sql::Text(other.to_string()),
        })
    };
    let due_date = match pick("due_date") {
        Sql::Text(s) => Some(s),
        _ => None,
    };
    let due = super::repeat::next_due(due_date.as_deref(), rule, today);
    c.execute(
        "INSERT INTO tasks (user_id, list_id, title, notes, status, priority, flagged, due_date, due_time, repeat, position)
         VALUES (?, ?, ?, ?, 'todo', ?, ?, ?, ?, ?, ?)",
        params_from_iter([
            pick("user_id"),
            pick("list_id"),
            pick("title"),
            pick("notes"),
            pick("priority"),
            pick("flagged"),
            due.map_or(Sql::Null, Sql::Text),
            pick("due_time"),
            Sql::Text(rule.to_string()),
            pick("position"),
        ]),
    )?;
    let id = c.last_insert_rowid();
    let old_id = base["id"].as_i64().unwrap_or(0);
    let tags = match &f.tags {
        Some(t) => t.clone(),
        None => all(c, "SELECT tag FROM task_tags WHERE task_id = ?", [old_id])?
            .iter()
            .filter_map(|r| r["tag"].as_str().map(str::to_owned))
            .collect(),
    };
    set_tags(c, id, &tags)?;
    let items: Vec<(String, bool)> = match &f.checklist {
        Some(l) => l.iter().map(|(t, _)| (t.clone(), false)).collect(),
        None => all(c, "SELECT text FROM checklist WHERE task_id = ? ORDER BY position, id", [old_id])?
            .iter()
            .filter_map(|r| r["text"].as_str().map(|t| (t.to_owned(), false)))
            .collect(),
    };
    set_checklist(c, id, &items)?;
    Ok(id)
}

pub fn delete_task(c: &Connection, uid: &str, id: i64) -> AppResult<()> {
    let row = row_of(c, uid, id)?;
    run(c, "DELETE FROM tasks WHERE id = ? AND user_id = ?", params![row["id"].as_i64(), uid])?;
    Ok(())
}

/// Puts tasks (or lists, or groups of lists) in this order (the ones given; the rest keep theirs).
pub fn reorder(c: &Connection, uid: &str, ids: Option<&Value>, table: &str) -> AppResult<()> {
    let Some(ids) = ids.and_then(Value::as_array).filter(|a| a.len() <= 5000) else {
        return Err(AppError::bad("Send the ids in their new order."));
    };
    let table = match table {
        "lists" => "lists",
        "groups" => "list_groups",
        _ => "tasks",
    };
    for (i, id) in ids.iter().enumerate() {
        let id = v::id(Some(id))?;
        run(c, &format!("UPDATE {table} SET position = ? WHERE id = ? AND user_id = ?"), params![i64::try_from(i).unwrap_or(0), id, uid])?;
    }
    Ok(())
}

/// Removes done tasks (of one list, or all): "Clear completed".
pub fn clear_done(c: &Connection, uid: &str, list: Option<&Value>) -> AppResult<usize> {
    Ok(match list {
        Some(Value::String(s)) if s == "inbox" => {
            run(c, "DELETE FROM tasks WHERE user_id = ? AND status = 'done' AND list_id IS NULL", [uid])?
        }
        l if crate::js::truthy(l) => {
            run(c, "DELETE FROM tasks WHERE user_id = ? AND status = 'done' AND list_id = ?", params![uid, v::id(l)?])?
        }
        _ => run(c, "DELETE FROM tasks WHERE user_id = ? AND status = 'done'", [uid])?,
    })
}

/* lists */

fn list_shape(l: &Value) -> Value {
    json!({
        "id": l["id"], "name": l["name"], "color": l["color"], "icon": l["icon"], "position": l["position"], "groupId": l["group_id"],
        "open": if l["open"].is_null() { json!(0) } else { l["open"].clone() },
        "done": if l["done"].is_null() { json!(0) } else { l["done"].clone() },
    })
}

pub fn lists(c: &Connection, uid: &str) -> AppResult<Vec<Value>> {
    Ok(all(
        c,
        "SELECT l.*, COALESCE(SUM(t.status != 'done'), 0) AS open, COALESCE(SUM(t.status = 'done'), 0) AS done
         FROM lists l LEFT JOIN tasks t ON t.list_id = l.id WHERE l.user_id = ? GROUP BY l.id ORDER BY l.position, l.id",
        [uid],
    )?
    .iter()
    .map(list_shape)
    .collect())
}

fn list_of(c: &Connection, uid: &str, id: i64) -> AppResult<Value> {
    one(c, "SELECT * FROM lists WHERE id = ? AND user_id = ?", params![id, uid])?
        .ok_or_else(|| AppError::not_found("That list doesn’t exist any more."))
}

pub fn create_list(c: &Connection, uid: &str, body: &Map<String, Value>) -> AppResult<Value> {
    if scalar::<i64>(c, "SELECT COUNT(*) FROM lists WHERE user_id = ?", [uid])?.unwrap_or(0) >= 200 {
        return Err(AppError::bad("You can have at most 200 lists."));
    }
    let pos = scalar::<Option<f64>>(c, "SELECT MAX(position) FROM lists WHERE user_id = ?", [uid])?.flatten().unwrap_or(-1.0) + 1.0;
    let name = v::text(body.get("name"), "The name", 80, true)?;
    let color = v::color(Some(body.get("color").filter(|c| !c.is_null()).unwrap_or(&json!("#8b5cf6"))))?;
    let icon = v::icon(body.get("icon"))?;
    let group = own_group(c, uid, body.get("groupId"))?;
    c.execute(
        "INSERT INTO lists (user_id, name, color, icon, position, group_id) VALUES (?, ?, ?, ?, ?, ?)",
        params![uid, name, color, icon, pos, group],
    )?;
    Ok(list_shape(&list_of(c, uid, c.last_insert_rowid())?))
}

pub fn update_list(c: &Connection, uid: &str, id: i64, body: &Map<String, Value>) -> AppResult<Value> {
    let l = list_of(c, uid, id)?;
    let lid = l["id"].as_i64().unwrap_or(0);
    let name = match body.get("name") {
        Some(n) => v::text(Some(n), "The name", 80, true)?,
        None => l["name"].as_str().unwrap_or("").to_owned(),
    };
    let color = match body.get("color") {
        Some(x) => v::color(Some(x))?,
        None => l["color"].as_str().unwrap_or("").to_owned(),
    };
    let icon = match body.get("icon") {
        Some(x) => v::icon(Some(x))?,
        None => l["icon"].as_str().unwrap_or("").to_owned(),
    };
    let group = match body.get("groupId") {
        Some(g) => own_group(c, uid, Some(g))?,
        None => l["group_id"].as_i64(),
    };
    run(c, "UPDATE lists SET name = ?, color = ?, icon = ?, group_id = ? WHERE id = ?", params![name, color, icon, group, lid])?;
    Ok(lists(c, uid)?.into_iter().find(|x| x["id"].as_i64() == Some(lid)).unwrap_or(Value::Null))
}

/// Deletes a list; its tasks go to the Inbox, or with it.
pub fn delete_list(c: &Connection, uid: &str, id: i64, keep_tasks: bool) -> AppResult<()> {
    let l = list_of(c, uid, id)?;
    let lid = l["id"].as_i64().unwrap_or(0);
    if !keep_tasks {
        run(c, "DELETE FROM tasks WHERE list_id = ? AND user_id = ?", params![lid, uid])?;
    }
    run(c, "DELETE FROM lists WHERE id = ?", [lid])?; // the rest: list_id becomes NULL (ON DELETE SET NULL)
    Ok(())
}

/* tags and preferences */

pub fn tags_of(c: &Connection, uid: &str) -> AppResult<Vec<Value>> {
    Ok(all(
        c,
        "SELECT tt.tag AS name, COUNT(*) AS count, SUM(t.status != 'done') AS open FROM task_tags tt
         JOIN tasks t ON t.id = tt.task_id WHERE t.user_id = ? GROUP BY tt.tag COLLATE NOCASE ORDER BY tt.tag COLLATE NOCASE",
        [uid],
    )?)
}

/// Renames a tag on every task of the account (merging with an existing one), or removes it (to = None).
pub fn rename_tag(c: &Connection, uid: &str, from: &str, to: Option<&Value>) -> AppResult<usize> {
    let ids: Vec<i64> = all(
        c,
        "SELECT tt.task_id AS id FROM task_tags tt JOIN tasks t ON t.id = tt.task_id WHERE t.user_id = ? AND tt.tag = ?",
        params![uid, from],
    )?
    .iter()
    .filter_map(|r| r["id"].as_i64())
    .collect();
    let target = match to {
        None => None,
        Some(t) => {
            let cleaned = v::tags(Some(&json!([t])))?;
            match cleaned.into_iter().next() {
                Some(s) => Some(s),
                None => return Err(AppError::bad("The new name can’t be empty.")),
            }
        }
    };
    for id in &ids {
        run(c, "DELETE FROM task_tags WHERE task_id = ? AND tag = ?", params![id, from])?;
        if let Some(t) = &target {
            run(c, "INSERT OR IGNORE INTO task_tags (task_id, tag) VALUES (?, ?)", params![id, t])?;
        }
    }
    Ok(ids.len())
}

pub fn prefs(c: &Connection, uid: &str) -> AppResult<Value> {
    let saved: Value = scalar::<String>(c, "SELECT value FROM prefs WHERE user_id = ?", [uid])?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let pick = |k: &str, d: Value| saved.get(k).filter(|v| !v.is_null()).cloned().unwrap_or(d);
    // only known settings (showDoneInLists went in Tick 1.1: done tasks always show under the list)
    Ok(
        json!({ "weekStart": pick("weekStart", json!(1)), "startView": pick("startView", json!("today")), "sort": pick("sort", json!("manual")) }),
    )
}

pub fn set_prefs(c: &Connection, uid: &str, body: &Map<String, Value>) -> AppResult<Value> {
    let mut p = prefs(c, uid)?;
    if let Some(w) = body.get("weekStart") {
        let n = crate::js::num(Some(w));
        if n != 0.0 && n != 1.0 {
            return Err(AppError::bad("The week starts on Sunday (0) or Monday (1)."));
        }
        p["weekStart"] = json!(n as i64);
    }
    if let Some(s) = body.get("startView") {
        if !matches!(s.as_str(), Some("inbox" | "today" | "upcoming" | "all")) {
            return Err(AppError::bad("Start in Inbox, Today, Upcoming or All."));
        }
        p["startView"] = s.clone();
    }
    if let Some(s) = body.get("sort") {
        if !matches!(s.as_str(), Some("manual" | "due" | "priority" | "title" | "created")) {
            return Err(AppError::bad("Unknown sort order."));
        }
        p["sort"] = s.clone();
    }
    run(
        c,
        "INSERT INTO prefs (user_id, value) VALUES (?, ?) ON CONFLICT(user_id) DO UPDATE SET value = excluded.value",
        params![uid, p.to_string()],
    )?;
    Ok(p)
}

/* for the rest of the server */

pub fn delete_user(c: &Connection, uid: &str) -> rusqlite::Result<()> {
    // tags and checklists go along (ON DELETE CASCADE)
    c.execute("DELETE FROM tasks WHERE user_id = ?", [uid])?;
    c.execute("DELETE FROM lists WHERE user_id = ?", [uid])?;
    c.execute("DELETE FROM list_groups WHERE user_id = ?", [uid])?;
    c.execute("DELETE FROM prefs WHERE user_id = ?", [uid])?;
    Ok(())
}

pub fn open_count(c: &Connection, uid: &str) -> i64 {
    scalar(c, "SELECT COUNT(*) FROM tasks WHERE user_id = ? AND status != 'done'", [uid]).ok().flatten().unwrap_or(0)
}

pub fn total_count(c: &Connection) -> i64 {
    scalar(c, "SELECT COUNT(*) FROM tasks", []).ok().flatten().unwrap_or(0)
}
