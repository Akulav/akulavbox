//! Tick's tools for the AI connector (`connector::tools`). They go through Tick's own API (/tasks/api),
//! so validation, repeats and ownership work exactly as in the page.

use std::collections::HashMap;

use axum::http::Method;
use serde_json::{Map, Value, json};

use crate::connector::tools::{Ctx, Payload, Tool, ToolError, ToolResult, int_arg, list_arg, need, str_arg};
use crate::js::truthy;

const API: &str = "/tasks/api";
const PRIORITY: &[&str] = &["none", "low", "medium", "high"];

fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

type Lists = HashMap<String, Value>;

/// A task as the AI sees it: only the fields that say something.
fn task(t: &Value, lists: &Lists) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), t["id"].clone());
    o.insert("title".into(), t["title"].clone());
    o.insert("status".into(), t["status"].clone());
    if truthy(t.get("notes")) {
        o.insert("notes".into(), t["notes"].clone());
    }
    let list_id = &t["listId"];
    if truthy(Some(list_id)) {
        o.insert("list".into(), lists.get(&list_id.to_string()).cloned().unwrap_or_else(|| list_id.clone()));
        o.insert("list_id".into(), list_id.clone());
    } else {
        o.insert("list".into(), json!("Inbox"));
    }
    if let Some(due) = t["dueDate"].as_str().filter(|d| !d.is_empty()) {
        let due = match t["dueTime"].as_str().filter(|d| !d.is_empty()) {
            Some(time) => format!("{due} {time}"),
            None => due.to_owned(),
        };
        o.insert("due".into(), json!(due));
    }
    if let Some(p) = t["priority"].as_i64().filter(|p| *p != 0) {
        let label = usize::try_from(p).ok().and_then(|i| PRIORITY.get(i)).map_or_else(|| json!(p), |l| json!(l));
        o.insert("priority".into(), label);
    }
    if truthy(t.get("flagged")) {
        o.insert("flagged".into(), json!(true));
    }
    if t["tags"].as_array().is_some_and(|a| !a.is_empty()) {
        o.insert("tags".into(), t["tags"].clone());
    }
    if let Some(items) = t["checklist"].as_array().filter(|a| !a.is_empty()) {
        let lines: Vec<String> = items
            .iter()
            .map(|i| format!("{} {}", if truthy(i.get("done")) { "[x]" } else { "[ ]" }, crate::js::string(i.get("text"))))
            .collect();
        o.insert("checklist".into(), json!(lines));
    }
    if truthy(t.get("repeat")) {
        o.insert("repeats".into(), t["repeat"].clone());
    }
    if truthy(t.get("completedAt")) {
        o.insert("completed_at".into(), t["completedAt"].clone());
    }
    Value::Object(o)
}

/// The fields a tool may set, in Tick's API names (only those the AI gave).
fn body(a: &Value) -> Map<String, Value> {
    let mut b = Map::new();
    let or_null = |v: &Value| if truthy(Some(v)) { v.clone() } else { Value::Null };
    if let Some(v) = a.get("title") {
        b.insert("title".into(), json!(str_arg(Some(v), 500)));
    }
    if let Some(v) = a.get("notes") {
        b.insert("notes".into(), json!(v.as_str().unwrap_or("")));
    }
    if let Some(v) = a.get("list_id") {
        b.insert("listId".into(), if v.is_null() || v == "" { Value::Null } else { v.clone() });
    }
    if let Some(v) = a.get("due_date") {
        b.insert("dueDate".into(), or_null(v));
    }
    if let Some(v) = a.get("due_time") {
        b.insert("dueTime".into(), or_null(v));
    }
    if let Some(v) = a.get("priority") {
        let p = if v.is_number() { v.clone() } else { json!(v.as_str().and_then(|s| PRIORITY.iter().position(|x| *x == s)).unwrap_or(0)) };
        b.insert("priority".into(), p);
    }
    if let Some(v) = a.get("flagged") {
        b.insert("flagged".into(), json!(truthy(Some(v))));
    }
    if let Some(v) = a.get("tags") {
        b.insert("tags".into(), json!(list_arg(Some(v))));
    }
    if let Some(v) = a.get("checklist") {
        let items: Vec<Value> = list_arg(Some(v)).into_iter().map(|i| if i.is_string() { json!({ "text": i }) } else { i }).collect();
        b.insert("checklist".into(), json!(items));
    }
    if let Some(v) = a.get("repeat") {
        b.insert("repeat".into(), or_null(v));
    }
    if let Some(v) = a.get("status") {
        b.insert("status".into(), v.clone());
    }
    b
}

fn fields() -> Value {
    json!({
        "title": { "type": "string" },
        "notes": { "type": "string", "description": "Markdown is fine" },
        "list_id": { "type": ["integer", "null"], "description": "A list id from tick_lists; null for the Inbox" },
        "due_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
        "due_time": { "type": ["string", "null"], "description": "HH:MM, 24-hour (needs a due date)" },
        "priority": { "type": "string", "enum": PRIORITY },
        "flagged": { "type": "boolean" },
        "tags": { "type": "array", "items": { "type": "string" } },
        "checklist": { "type": "array", "items": { "type": "string" }, "description": "Steps, as plain text" },
        "repeat": { "type": ["object", "null"], "description": "e.g. { \"every\": 1, \"unit\": \"week\", \"weekdays\": [1,3] } or { \"every\": 2, \"unit\": \"day\" }; units: day, week, month, year" },
    })
}

async fn lists_of(ctx: &Ctx) -> Result<Vec<Value>, ToolError> {
    let r = ctx.get("tasks", &format!("{API}/lists")).await?;
    Ok(r["lists"].as_array().cloned().unwrap_or_default())
}

fn names_of(lists: &[Value]) -> Lists {
    lists.iter().map(|l| (l["id"].to_string(), l["name"].clone())).collect()
}

async fn list_names(ctx: &Ctx) -> Result<Lists, ToolError> {
    Ok(names_of(&lists_of(ctx).await?))
}

fn task_id(a: &Value) -> i64 {
    int_arg(a.get("id"), 0, 0, 9_007_199_254_740_991)
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "tick_lists",
            app: Some("tasks"),
            write: false,
            destructive: false,
            title: "Tick lists, groups and tags",
            description: "The lists (with how many open and done tasks each has), the groups they are in, and the tags in use.",
            input: || json!({}),
            required: &[],
            run: |ctx, _| Box::pin(lists(ctx)),
        },
        Tool {
            name: "tick_list_tasks",
            app: Some("tasks"),
            write: false,
            destructive: false,
            title: "List Tick tasks",
            description: "Open tasks, optionally only one list, one group of lists, one tag, those due by a date, or matching a text. With done: true, recently completed tasks instead.",
            input: || {
                json!({
                    "list_id": { "type": ["integer", "string"], "description": "A list id, or \"inbox\"" },
                    "group_id": { "type": "integer", "description": "A group id from tick_lists: tasks of every list in it" },
                    "tag": { "type": "string" },
                    "due_by": { "type": "string", "description": "YYYY-MM-DD: only tasks due on or before it (overdue included)" },
                    "query": { "type": "string", "description": "Text in the title or notes" },
                    "done": { "type": "boolean", "description": "Completed tasks instead of open ones" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                })
            },
            required: &[],
            run: |ctx, a| Box::pin(list_tasks(ctx, a)),
        },
        Tool {
            name: "tick_add_task",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Add a Tick task",
            description: "A new task (in the Inbox unless a list is given), with an optional due date and time, priority, tags, checklist and repeat.",
            input: fields,
            required: &["title"],
            run: |ctx, a| Box::pin(add_task(ctx, a)),
        },
        Tool {
            name: "tick_update_task",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Change a Tick task",
            description: "Change any of a task’s fields; the ones left out stay as they are. Use tick_complete_task to tick it off.",
            input: || {
                let mut f = fields();
                f["id"] = json!({ "type": "integer" });
                f["status"] = json!({ "type": "string", "enum": ["todo", "done"] });
                f
            },
            required: &["id"],
            run: |ctx, a| Box::pin(update_task(ctx, a)),
        },
        Tool {
            name: "tick_complete_task",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Tick off a task",
            description: "Mark a task done (a repeating one gets its next copy), or open it again with done: false.",
            input: || json!({ "id": { "type": "integer" }, "done": { "type": "boolean", "default": true } }),
            required: &["id"],
            run: |ctx, a| Box::pin(complete_task(ctx, a)),
        },
        Tool {
            name: "tick_delete_task",
            app: Some("tasks"),
            write: true,
            destructive: true,
            title: "Delete a Tick task",
            description: "Delete a task for good (there is no trash in Tick). Prefer tick_complete_task for finished work.",
            input: || json!({ "id": { "type": "integer" } }),
            required: &["id"],
            run: |ctx, a| Box::pin(delete_task(ctx, a)),
        },
        Tool {
            name: "tick_create_list",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Create a Tick list",
            description: "A new list for tasks, in a group if one is given.",
            input: || {
                json!({
                    "name": { "type": "string" },
                    "color": { "type": "string", "description": "#rrggbb (optional)" },
                    "group_id": { "type": "integer", "description": "A group id from tick_lists (optional)" },
                })
            },
            required: &["name"],
            run: |ctx, a| Box::pin(create_list(ctx, a)),
        },
        Tool {
            name: "tick_create_group",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Group Tick lists",
            description: "A new group that holds lists (e.g. “Home” over Groceries and Repairs). Lists given here move into it.",
            input: || {
                json!({
                    "name": { "type": "string" },
                    "list_ids": { "type": "array", "items": { "type": "integer" }, "description": "List ids from tick_lists" },
                })
            },
            required: &["name"],
            run: |ctx, a| Box::pin(create_group(ctx, a)),
        },
        Tool {
            name: "tick_move_list",
            app: Some("tasks"),
            write: true,
            destructive: false,
            title: "Move a Tick list to a group",
            description: "Put a list in a group, or take it out of its group with group_id: null.",
            input: || {
                json!({
                    "list_id": { "type": "integer" },
                    "group_id": { "type": ["integer", "null"], "description": "A group id from tick_lists; null for no group" },
                })
            },
            required: &["list_id", "group_id"],
            run: |ctx, a| Box::pin(move_list(ctx, a)),
        },
    ]
}

async fn lists(ctx: Ctx) -> ToolResult {
    let tags_url = format!("{API}/tags");
    let lists_url = format!("{API}/lists");
    let (r, tags) = tokio::try_join!(ctx.get("tasks", &lists_url), ctx.get("tasks", &tags_url))?;
    let rows = |key: &str| r[key].as_array().cloned().unwrap_or_default();
    let lists: Vec<Value> = rows("lists")
        .iter()
        .map(|l| json!({ "id": l["id"], "name": l["name"], "group_id": l["groupId"], "open": l["open"], "done": l["done"] }))
        .collect();
    let groups: Vec<Value> = rows("groups").iter().map(|g| json!({ "id": g["id"], "name": g["name"] })).collect();
    Ok(json!({ "lists": lists, "groups": groups, "tags": tags["tags"] }))
}

async fn list_tasks(ctx: Ctx, a: Value) -> ToolResult {
    let lists = lists_of(&ctx).await?;
    let names = names_of(&lists);
    let limit = int_arg(a.get("limit"), 100, 1, 500);
    let list_id = a.get("list_id").filter(|v| !v.is_null() && *v != "");
    let group_id = a.get("group_id").filter(|v| !v.is_null() && *v != "").map(|v| crate::js::string(Some(v)));
    let mut items: Vec<Value> = if truthy(a.get("done")) {
        let query = {
            let mut q = url::form_urlencoded::Serializer::new(String::new());
            q.append_pair("limit", &limit.to_string());
            if let Some(id) = list_id {
                q.append_pair("listId", &crate::js::string(Some(id)));
            }
            if let Some(id) = &group_id {
                q.append_pair("groupId", id);
            }
            q.finish()
        };
        let r = ctx.get("tasks", &format!("{API}/tasks/done?{query}")).await?;
        r["items"].as_array().cloned().unwrap_or_default()
    } else {
        let r = ctx.get("tasks", &format!("{API}/tasks")).await?;
        let mut items = r["tasks"].as_array().cloned().unwrap_or_default();
        match list_id {
            Some(v) if v == "inbox" => items.retain(|t| !truthy(t.get("listId"))),
            Some(v) => {
                let want = crate::js::string(Some(v));
                items.retain(|t| crate::js::string(t.get("listId")) == want);
            }
            None => {}
        }
        if let Some(group) = &group_id {
            let ids: Vec<&Value> = lists
                .iter()
                .filter(|l| truthy(l.get("groupId")) && crate::js::string(l.get("groupId")) == *group)
                .map(|l| &l["id"])
                .collect();
            items.retain(|t| ids.contains(&&t["listId"]));
        }
        if truthy(a.get("due_by")) {
            let by = str_arg(a.get("due_by"), 10);
            items.retain(|t| t["dueDate"].as_str().is_some_and(|d| !d.is_empty() && d <= by.as_str()));
        }
        // soonest due first, then the most important, then the list's own order
        items.sort_by(|x, y| {
            let due = |t: &Value| t["dueDate"].as_str().filter(|d| !d.is_empty()).unwrap_or("9999").to_owned();
            due(x)
                .cmp(&due(y))
                .then_with(|| y["priority"].as_i64().unwrap_or(0).cmp(&x["priority"].as_i64().unwrap_or(0)))
                .then_with(|| x["position"].as_f64().unwrap_or(0.0).total_cmp(&y["position"].as_f64().unwrap_or(0.0)))
        });
        items
    };
    if truthy(a.get("tag")) {
        let tag = str_arg(a.get("tag"), 60);
        let tag = tag.trim_start_matches('#').to_lowercase();
        items.retain(|t| t["tags"].as_array().into_iter().flatten().any(|x| x.as_str().is_some_and(|x| x.to_lowercase() == tag)));
    }
    if truthy(a.get("query")) {
        let q = str_arg(a.get("query"), 200).to_lowercase();
        items.retain(|t| {
            format!("{}\n{}", crate::js::string(t.get("title")), crate::js::string(t.get("notes"))).to_lowercase().contains(&q)
        });
    }
    let total = items.len();
    let shown: Vec<Value> = items.iter().take(usize::try_from(limit).unwrap_or(100)).map(|t| task(t, &names)).collect();
    Ok(json!({ "today": today(), "total": total, "tasks": shown }))
}

async fn add_task(ctx: Ctx, a: Value) -> ToolResult {
    need(str_arg(a.get("title"), 500), "title")?;
    let names = list_names(&ctx).await?;
    let r = ctx.call("tasks", Method::POST, &format!("{API}/tasks"), Payload::Json(Value::Object(body(&a)))).await?;
    Ok(json!({ "task": task(&r["task"], &names) }))
}

/// A change sent to a task, answered as the task (and the next copy of a repeating one).
async fn patch_task(ctx: &Ctx, id: i64, mut b: Map<String, Value>) -> ToolResult {
    let names = list_names(ctx).await?;
    b.insert("today".into(), json!(today()));
    let r = ctx.call("tasks", Method::PATCH, &format!("{API}/tasks/{id}"), Payload::Json(Value::Object(b))).await?;
    let mut out = json!({ "task": task(&r["task"], &names) });
    if truthy(r.get("next")) {
        out["next_repeat"] = task(&r["next"], &names);
    }
    Ok(out)
}

async fn update_task(ctx: Ctx, a: Value) -> ToolResult {
    patch_task(&ctx, task_id(&a), body(&a)).await
}

async fn complete_task(ctx: Ctx, a: Value) -> ToolResult {
    let status = if a.get("done") == Some(&Value::Bool(false)) { "todo" } else { "done" };
    let mut b = Map::new();
    b.insert("status".into(), json!(status));
    patch_task(&ctx, task_id(&a), b).await
}

async fn delete_task(ctx: Ctx, a: Value) -> ToolResult {
    ctx.call("tasks", Method::DELETE, &format!("{API}/tasks/{}", task_id(&a)), Payload::None).await
}

async fn create_list(ctx: Ctx, a: Value) -> ToolResult {
    let name = need(str_arg(a.get("name"), 80), "name")?;
    let color = a["color"].as_str().filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit()));
    let body = json!({ "name": name, "color": color.unwrap_or("#8b5cf6"), "icon": "list", "groupId": a["group_id"] });
    let r = ctx.call("tasks", Method::POST, &format!("{API}/lists"), Payload::Json(body)).await?;
    if !r["list"].is_object() {
        return Err(ToolError::new("The list could not be made."));
    }
    Ok(json!({ "list": { "id": r["list"]["id"], "name": r["list"]["name"], "group_id": r["list"]["groupId"] } }))
}

async fn create_group(ctx: Ctx, a: Value) -> ToolResult {
    let name = need(str_arg(a.get("name"), 80), "name")?;
    let body = json!({ "name": name, "listIds": list_arg(a.get("list_ids")) });
    let r = ctx.call("tasks", Method::POST, &format!("{API}/groups"), Payload::Json(body)).await?;
    let id = &r["group"]["id"];
    let lists: Vec<Value> = r["lists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["groupId"] == *id)
        .map(|l| json!({ "id": l["id"], "name": l["name"] }))
        .collect();
    Ok(json!({ "group": { "id": id, "name": r["group"]["name"], "lists": lists } }))
}

async fn move_list(ctx: Ctx, a: Value) -> ToolResult {
    let Some(group) = a.get("group_id") else {
        return Err(ToolError::new("Give group_id: a group’s id, or null for no group."));
    };
    let id = int_arg(a.get("list_id"), 0, 0, 9_007_199_254_740_991);
    let r = ctx.call("tasks", Method::PATCH, &format!("{API}/lists/{id}"), Payload::Json(json!({ "groupId": group }))).await?;
    Ok(json!({ "list": { "id": r["list"]["id"], "name": r["list"]["name"], "group_id": r["list"]["groupId"] } }))
}
