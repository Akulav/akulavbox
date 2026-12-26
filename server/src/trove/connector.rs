//! Trove's tools for the AI connector (`connector::tools`). They go through Trove's own API (/api/…), so
//! ownership, hidden library folders, quotas and validation work exactly as in the page.

use axum::http::{Method, header};
use serde_json::{Map, Value, json};

use crate::connector::tools::{
    Ctx, Payload, Tool, ToolError, ToolResult, file_content, int_arg, is_image, is_text, list_arg, multipart, need, str_arg,
};
use crate::http::encode_component as enc;

fn file_shape(f: &Value) -> Value {
    let mut out = json!({
        "id": f["id"], "name": f["filename"], "size_bytes": f["size_bytes"], "type": f["mime_type"],
        "created_at": f["created_at"], "shared": crate::js::truthy(f.get("public_hash")),
    });
    if f.get("folder_name").is_some() {
        out["folder"] = f["folder_name"].clone();
        out["folder_id"] = f["folder_id"].clone();
    }
    out
}

fn folder_shape(f: &Value) -> Value {
    let mut out = json!({ "id": f["id"], "name": f["name"] });
    if f.get("item_count").is_some() {
        out["items"] = f["item_count"].clone();
        out["size_bytes"] = f["size_bytes"].clone();
    }
    if let Some(key) = f["system_key"].as_str().filter(|k| !k.is_empty()) {
        out["library"] = json!(key);
    }
    out
}

fn shapes(v: &Value, f: fn(&Value) -> Value) -> Vec<Value> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

/// A file of the account that Trove would show (not trashed, not in a hidden folder), or an error.
async fn own_file(ctx: &Ctx, id: &Value) -> Result<Value, ToolError> {
    let user = ctx.user.id.clone();
    let id = crate::js::string(Some(id));
    let f = ctx
        .state
        .db
        .call(move |c| {
            let f = crate::db::one(
                c,
                "SELECT f.*, d.system_key FROM files f LEFT JOIN folders d ON d.id = f.folder_id
                 WHERE f.id = ? AND f.owner_id = ? AND f.trashed_at IS NULL",
                [&id, &user],
            )?;
            let hidden = super::library::hidden_keys(c, &user);
            Ok(f.filter(|f| f["system_key"].as_str().is_none_or(|k| !hidden.contains(&k))))
        })
        .await?;
    f.ok_or_else(|| ToolError::new("File not found."))
}

const SECTIONS: &[&str] = &["photos", "music", "videos", "books"];

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "trove_list_folder",
            app: Some("box"),
            write: false,
            destructive: false,
            title: "List a Trove folder",
            description: "The folders and files in a Trove folder (the top level when folder_id is left out), with sizes. Library folders (Photos, Music, Videos, Books) are marked.",
            input: || json!({ "folder_id": { "type": "string", "description": "A folder id from an earlier listing; leave out for the top level" } }),
            required: &[],
            run: |ctx, a| Box::pin(list_folder(ctx, a)),
        },
        Tool {
            name: "trove_search",
            app: Some("box"),
            write: false,
            destructive: false,
            title: "Search Trove",
            description: "Files and folders whose name contains the text, across the whole of Trove.",
            input: || json!({ "query": { "type": "string", "description": "At least 2 characters" } }),
            required: &["query"],
            run: |ctx, a| Box::pin(search(ctx, a)),
        },
        Tool {
            name: "trove_library",
            app: Some("box"),
            write: false,
            destructive: false,
            title: "List a Trove library",
            description: "The items of a library section (photos, music, videos or books) with their details (title, artist or creator, album or series, length), newest first.",
            input: || {
                json!({
                    "section": { "type": "string", "enum": SECTIONS },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                    "query": { "type": "string", "description": "Only items whose name or details contain this" },
                })
            },
            required: &["section"],
            run: |ctx, a| Box::pin(library(ctx, a)),
        },
        Tool {
            name: "trove_read_file",
            app: Some("box"),
            write: false,
            destructive: false,
            title: "Read a Trove file",
            description: "The contents of a text file (notes, code, CSV, Markdown, …, up to 2 MB), or an image (up to 4 MB; larger photos come as a preview). Other files give their details only.",
            input: || json!({ "file_id": { "type": "string" } }),
            required: &["file_id"],
            run: |ctx, a| Box::pin(read_file(ctx, a)),
        },
        Tool {
            name: "trove_create_folder",
            app: Some("box"),
            write: true,
            destructive: false,
            title: "Create a Trove folder",
            description: "A new folder, at the top level or inside another folder (not inside a library folder).",
            input: || json!({ "name": { "type": "string" }, "parent_id": { "type": "string", "description": "Leave out for the top level" } }),
            required: &["name"],
            run: |ctx, a| Box::pin(create_folder(ctx, a)),
        },
        Tool {
            name: "trove_write_text_file",
            app: Some("box"),
            write: true,
            destructive: false,
            title: "Save a new text file in Trove",
            description: "Save text (a note, Markdown, CSV, code, …) as a new file. It counts towards the account’s storage.",
            input: || {
                json!({
                    "name": { "type": "string", "description": "File name with its extension, e.g. \"notes.md\"" },
                    "content": { "type": "string" },
                    "folder_id": { "type": "string", "description": "Leave out for the top level" },
                })
            },
            required: &["name", "content"],
            run: |ctx, a| Box::pin(write_text_file(ctx, a)),
        },
        Tool {
            name: "trove_update_text_file",
            app: Some("box"),
            write: true,
            destructive: false,
            title: "Replace a Trove text file",
            description: "Replace the whole contents of an existing text file (it keeps its name, folder and share link).",
            input: || json!({ "file_id": { "type": "string" }, "content": { "type": "string" } }),
            required: &["file_id", "content"],
            run: |ctx, a| Box::pin(update_text_file(ctx, a)),
        },
        Tool {
            name: "trove_rename",
            app: Some("box"),
            write: true,
            destructive: false,
            title: "Rename in Trove",
            description: "Rename a file or a folder (give one of file_id or folder_id).",
            input: || json!({ "file_id": { "type": "string" }, "folder_id": { "type": "string" }, "name": { "type": "string" } }),
            required: &["name"],
            run: |ctx, a| Box::pin(rename(ctx, a)),
        },
        Tool {
            name: "trove_move",
            app: Some("box"),
            write: true,
            destructive: false,
            title: "Move in Trove",
            description: "Move files and folders into another folder (to_folder_id), or to the top level when it is left out.",
            input: || {
                json!({
                    "file_ids": { "type": "array", "items": { "type": "string" } },
                    "folder_ids": { "type": "array", "items": { "type": "string" } },
                    "to_folder_id": { "type": "string" },
                })
            },
            required: &[],
            run: |ctx, a| Box::pin(move_items(ctx, a)),
        },
        Tool {
            name: "trove_trash",
            app: Some("box"),
            write: true,
            destructive: true,
            title: "Move to Trove’s trash",
            description: "Move files and folders to the trash. They can be restored from Trove’s Trash page until it is emptied.",
            input: || json!({ "file_ids": { "type": "array", "items": { "type": "string" } }, "folder_ids": { "type": "array", "items": { "type": "string" } } }),
            required: &[],
            run: |ctx, a| Box::pin(trash(ctx, a)),
        },
        Tool {
            name: "trove_videos_to_songs",
            app: Some("box"),
            write: true,
            destructive: true,
            title: "Convert videos to songs",
            description: "Save the sound of videos from the Videos library as songs in Music (same title, creator, tags and artwork). Runs in the background; the songs appear in Music as they finish. With delete_videos, each video moves to the trash once its song is saved: only when the user asked for that.",
            input: || {
                json!({
                    "file_ids": { "type": "array", "items": { "type": "string" }, "description": "Ids from trove_library with section videos" },
                    "delete_videos": { "type": "boolean", "default": false },
                })
            },
            required: &["file_ids"],
            run: |ctx, a| Box::pin(videos_to_songs(ctx, a)),
        },
    ]
}

async fn list_folder(ctx: Ctx, a: Value) -> ToolResult {
    let folder = str_arg(a.get("folder_id"), 64);
    let d = ctx.get("box", &format!("/api/directory/{}", enc(&folder))).await?;
    let path: Vec<&str> = d["currentPath"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
    let path = if path.is_empty() { "(top level)".to_owned() } else { path.join(" / ") };
    Ok(json!({ "path": path, "folders": shapes(&d["folders"], folder_shape), "files": shapes(&d["files"], file_shape) }))
}

async fn search(ctx: Ctx, a: Value) -> ToolResult {
    let d = ctx.get("box", &format!("/api/search?q={}", enc(&str_arg(a.get("query"), 200)))).await?;
    Ok(json!({ "files": shapes(&d["files"], file_shape), "folders": shapes(&d["folders"], folder_shape) }))
}

async fn library(ctx: Ctx, a: Value) -> ToolResult {
    let section = a["section"]
        .as_str()
        .and_then(|s| SECTIONS.iter().find(|x| **x == s))
        .ok_or_else(|| ToolError::new("section must be photos, music, videos or books."))?;
    let d = ctx.get("box", &format!("/api/library/{section}")).await?;
    let q = str_arg(a.get("query"), 200).to_lowercase();
    const PICK: &[&str] = &["title", "artist", "album", "creator", "series", "date", "duration", "width", "height", "genre", "author"];
    let mut items: Vec<Value> = d["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| {
            let mut o = Map::new();
            for (k, src) in
                [("id", "id"), ("name", "filename"), ("size_bytes", "size_bytes"), ("type", "mime_type"), ("created_at", "created_at")]
            {
                o.insert(k.into(), i[src].clone());
            }
            for k in PICK {
                if !i[*k].is_null() && i[*k] != "" {
                    o.insert((*k).into(), i[*k].clone());
                }
            }
            Value::Object(o)
        })
        .collect();
    if !q.is_empty() {
        items.retain(|i| i.to_string().to_lowercase().contains(&q));
    }
    let created = |v: &Value| crate::js::string(v.get("created_at"));
    items.sort_by_key(|v| std::cmp::Reverse(created(v)));
    let total = items.len();
    let limit = usize::try_from(int_arg(a.get("limit"), 100, 1, 500)).unwrap_or(100);
    items.truncate(limit);
    Ok(json!({ "total": total, "items": items }))
}

async fn read_file(ctx: Ctx, a: Value) -> ToolResult {
    let f = own_file(&ctx, &a["file_id"]).await?;
    let (name, mime) = (crate::js::string(f.get("filename")), crate::js::string(f.get("mime_type")));
    let size = f["size_bytes"].as_i64().unwrap_or(0);
    let mut info = json!({ "id": f["id"], "name": name, "size_bytes": size, "type": mime });
    let id = enc(f["id"].as_str().unwrap_or(""));
    if is_text(&name, &mime) {
        if size > 2 * 1024 * 1024 {
            info["note"] = json!("This text file is larger than 2 MB; open it in Trove.");
            return Ok(info);
        }
        let (_, body) = ctx.raw("box", Method::GET, &format!("/api/files/{id}/view"), Payload::None).await?;
        merge(&mut info, file_content(&name, &mime, &body));
        return Ok(info);
    }
    if is_image(&mime) {
        let url = if size <= 4 * 1024 * 1024 { format!("/api/files/{id}/view") } else { format!("/api/files/{id}/thumb?w=1200") };
        let (headers, body) = ctx.raw("box", Method::GET, &url, Payload::None).await?;
        let served = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or(&mime);
        let served = served.split(';').next().unwrap_or("").trim().to_owned();
        merge(&mut info, file_content(&name, &served, &body));
        return Ok(info);
    }
    info["note"] = json!("Only text files and images can be read through the connector.");
    Ok(info)
}

fn merge(into: &mut Value, extra: Map<String, Value>) {
    if let Some(o) = into.as_object_mut() {
        o.extend(extra);
    }
}

async fn create_folder(ctx: Ctx, a: Value) -> ToolResult {
    let name = need(str_arg(a.get("name"), 255), "name")?;
    let parent = Some(str_arg(a.get("parent_id"), 64)).filter(|s| !s.is_empty());
    ctx.call("box", Method::POST, "/api/folders", Payload::Json(json!({ "name": name, "parent_id": parent }))).await
}

async fn write_text_file(ctx: Ctx, a: Value) -> ToolResult {
    let name = need(str_arg(a.get("name"), 255), "name")?;
    let data = a["content"].as_str().unwrap_or("").as_bytes().to_vec();
    if data.len() > 5 * 1024 * 1024 {
        return Err(ToolError::new("The connector saves text files up to 5 MB."));
    }
    let lower = name.to_lowercase();
    let mime = if lower.ends_with(".md") {
        "text/markdown"
    } else if lower.ends_with(".csv") {
        "text/csv"
    } else if lower.ends_with(".json") {
        "application/json"
    } else {
        "text/plain"
    };
    let folder = Some(str_arg(a.get("folder_id"), 64)).filter(|s| !s.is_empty()).unwrap_or_else(|| "null".into());
    let fields = [
        ("upload_id", format!("ai-{}", crate::util::uuid())),
        ("chunk_index", "0".into()),
        ("total_chunks", "1".into()),
        ("total_size", data.len().to_string()),
        ("offset", "0".into()),
        ("folder_id", folder),
    ];
    let r = ctx.call("box", Method::POST, "/api/files/upload", multipart(&fields, (&name, mime, &data))).await?;
    Ok(json!({ "id": r["fileId"], "name": name, "size_bytes": data.len() }))
}

async fn update_text_file(ctx: Ctx, a: Value) -> ToolResult {
    let f = own_file(&ctx, &a["file_id"]).await?;
    if !is_text(f["filename"].as_str().unwrap_or(""), f["mime_type"].as_str().unwrap_or("")) {
        return Err(ToolError::new("Only text files can be replaced this way."));
    }
    let url = format!("/api/files/{}/content", enc(f["id"].as_str().unwrap_or("")));
    ctx.call("box", Method::PUT, &url, Payload::Json(json!({ "content": a["content"].as_str().unwrap_or("") }))).await
}

async fn rename(ctx: Ctx, a: Value) -> ToolResult {
    let name = need(str_arg(a.get("name"), 255), "name")?;
    let body = Payload::Json(json!({ "name": name }));
    if crate::js::truthy(a.get("file_id")) {
        let url = format!("/api/files/{}/name", enc(&str_arg(a.get("file_id"), 64)));
        return ctx.call("box", Method::PATCH, &url, body).await;
    }
    let folder = need(str_arg(a.get("folder_id"), 64), "file_id or folder_id")?;
    ctx.call("box", Method::PATCH, &format!("/api/folders/{}/name", enc(&folder)), body).await
}

async fn move_items(ctx: Ctx, a: Value) -> ToolResult {
    let to = Some(str_arg(a.get("to_folder_id"), 64)).filter(|s| !s.is_empty());
    let body = json!({ "files": list_arg(a.get("file_ids")), "folders": list_arg(a.get("folder_ids")), "folder_id": to });
    let r = ctx.call("box", Method::POST, "/api/items/move", Payload::Json(body)).await?;
    let errors: Vec<&str> = r["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !crate::js::truthy(r.get("moved")) && !errors.is_empty() {
        return Err(ToolError::new(errors.join(" ")));
    }
    Ok(r)
}

async fn trash(ctx: Ctx, a: Value) -> ToolResult {
    let body = json!({ "files": list_arg(a.get("file_ids")), "folders": list_arg(a.get("folder_ids")) });
    ctx.call("box", Method::POST, "/api/items/trash", Payload::Json(body)).await
}

async fn videos_to_songs(ctx: Ctx, a: Value) -> ToolResult {
    let body = json!({ "file_ids": list_arg(a.get("file_ids")), "delete_videos": a["delete_videos"].as_bool().unwrap_or(false) });
    let r = ctx.call("box", Method::POST, "/api/downloads/from-videos", Payload::Json(body)).await?;
    Ok(json!({ "converting": r["ids"].as_array().map_or(0, Vec::len), "skipped": r["skipped"] }))
}
