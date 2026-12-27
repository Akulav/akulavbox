//! Groups of lists ("Home" over Groceries, Repairs and Bills). A list is in one group or in none, and
//! deleting a group only lets its lists go: it never deletes a list or a task.

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::validate as v;
use crate::db::{all, one, run, scalar};
use crate::error::{AppError, AppResult};

const MAX_GROUPS: i64 = 100;

fn shape(g: &Value) -> Value {
    json!({ "id": g["id"], "name": g["name"], "position": g["position"] })
}

pub fn groups(c: &Connection, uid: &str) -> AppResult<Vec<Value>> {
    Ok(all(c, "SELECT * FROM list_groups WHERE user_id = ? ORDER BY position, id", [uid])?.iter().map(shape).collect())
}

fn group_of(c: &Connection, uid: &str, id: i64) -> AppResult<Value> {
    one(c, "SELECT * FROM list_groups WHERE id = ? AND user_id = ?", params![id, uid])?
        .ok_or_else(|| AppError::not_found("That group doesn’t exist any more."))
}

/// The group a list is to go in: one of the account's, or none.
pub fn own_group(c: &Connection, uid: &str, group: Option<&Value>) -> AppResult<Option<i64>> {
    if group.is_none_or(|g| g.is_null() || g.as_str() == Some("")) {
        return Ok(None);
    }
    let id = v::id(group)?;
    if scalar::<i64>(c, "SELECT 1 FROM list_groups WHERE id = ? AND user_id = ?", params![id, uid])?.is_none() {
        return Err(AppError::bad("That group doesn’t exist any more."));
    }
    Ok(Some(id))
}

/// Makes these the group's lists: the ones it had and that aren't given leave it.
fn set_lists(c: &Connection, uid: &str, group: i64, ids: &Value) -> AppResult<()> {
    let Some(ids) = ids.as_array().filter(|a| a.len() <= 200) else {
        return Err(AppError::bad("Send the ids of the group’s lists."));
    };
    run(c, "UPDATE lists SET group_id = NULL WHERE group_id = ? AND user_id = ?", params![group, uid])?;
    for id in ids {
        let id = v::id(Some(id))?;
        if run(c, "UPDATE lists SET group_id = ? WHERE id = ? AND user_id = ?", params![group, id, uid])? == 0 {
            return Err(AppError::bad("That list doesn’t exist any more."));
        }
    }
    Ok(())
}

pub fn create_group(c: &Connection, uid: &str, body: &Map<String, Value>) -> AppResult<Value> {
    if scalar::<i64>(c, "SELECT COUNT(*) FROM list_groups WHERE user_id = ?", [uid])?.unwrap_or(0) >= MAX_GROUPS {
        return Err(AppError::bad(format!("You can have at most {MAX_GROUPS} groups.")));
    }
    let name = v::text(body.get("name"), "The name", 80, true)?;
    let pos = scalar::<Option<f64>>(c, "SELECT MAX(position) FROM list_groups WHERE user_id = ?", [uid])?.flatten().unwrap_or(-1.0) + 1.0;
    c.execute("INSERT INTO list_groups (user_id, name, position) VALUES (?, ?, ?)", params![uid, name, pos])?;
    let id = c.last_insert_rowid();
    if let Some(ids) = body.get("listIds") {
        set_lists(c, uid, id, ids)?;
    }
    Ok(shape(&group_of(c, uid, id)?))
}

pub fn update_group(c: &Connection, uid: &str, id: i64, body: &Map<String, Value>) -> AppResult<Value> {
    group_of(c, uid, id)?;
    if let Some(n) = body.get("name") {
        let name = v::text(Some(n), "The name", 80, true)?;
        run(c, "UPDATE list_groups SET name = ? WHERE id = ?", params![name, id])?;
    }
    if let Some(ids) = body.get("listIds") {
        set_lists(c, uid, id, ids)?;
    }
    Ok(shape(&group_of(c, uid, id)?))
}

/// Deletes a group; its lists stay, in no group (ON DELETE SET NULL).
pub fn delete_group(c: &Connection, uid: &str, id: i64) -> AppResult<()> {
    group_of(c, uid, id)?;
    run(c, "DELETE FROM list_groups WHERE id = ?", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::store;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().expect("an object")
    }

    fn list(c: &Connection, uid: &str, name: &str) -> i64 {
        store::create_list(c, uid, &obj(json!({ "name": name }))).expect("a list")["id"].as_i64().expect("an id")
    }

    fn group_ids(c: &Connection, uid: &str) -> Vec<Value> {
        store::lists(c, uid).expect("lists").iter().map(|l| l["groupId"].clone()).collect()
    }

    #[test]
    fn lists_join_leave_and_outlive_a_group() {
        let dir = tempfile::tempdir().expect("a folder");
        let c = crate::tasks::db::open(&dir.path().join("tasks.db"), false).expect("the database opens");
        let (a, b) = (list(&c, "me", "Groceries"), list(&c, "me", "Repairs"));
        let theirs = list(&c, "you", "Theirs");

        let g = create_group(&c, "me", &obj(json!({ "name": " Home ", "listIds": [a, b] }))).expect("a group");
        let id = g["id"].as_i64().expect("an id");
        assert_eq!(g["name"], "Home");
        assert_eq!(group_ids(&c, "me"), [json!(id), json!(id)]);

        // the given lists replace the ones it had; a list can also leave by itself
        update_group(&c, "me", id, &obj(json!({ "listIds": [b] }))).expect("changed");
        assert_eq!(group_ids(&c, "me"), [Value::Null, json!(id)]);
        store::update_list(&c, "me", b, &obj(json!({ "name": "Fixes" }))).expect("renamed");
        assert_eq!(group_ids(&c, "me"), [Value::Null, json!(id)]);
        store::update_list(&c, "me", b, &obj(json!({ "groupId": null }))).expect("moved out");
        assert_eq!(group_ids(&c, "me"), [Value::Null, Value::Null]);

        // another account's lists and groups are out of reach
        assert!(update_group(&c, "me", id, &obj(json!({ "listIds": [theirs] }))).is_err());
        assert!(store::update_list(&c, "you", theirs, &obj(json!({ "groupId": id }))).is_err());
        assert!(delete_group(&c, "you", id).is_err());

        store::update_list(&c, "me", a, &obj(json!({ "groupId": id }))).expect("moved in");
        delete_group(&c, "me", id).expect("deleted");
        assert_eq!(group_ids(&c, "me"), [Value::Null, Value::Null]);
        assert!(groups(&c, "me").expect("groups").is_empty());
    }
}
