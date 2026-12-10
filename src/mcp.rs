use crate::api::{filter_from_json, Response};
use crate::db::{Error, Store, PLATFORMS, STATUSES};
use serde_json::{json, Value};

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26"];

pub fn handle(store: &Store, body: &str) -> Response {
    let msg: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => return Response::json(400, &rpc_error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    if msg.is_array() {
        return Response::json(400, &rpc_error(Value::Null, -32600, "batching is not supported"));
    }
    let Some(id) = msg.get("id").cloned() else {
        // Notifications (e.g. notifications/initialized) and responses get 202 with no body.
        return Response::empty(202);
    };
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let reply = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if PROTOCOL_VERSIONS.contains(&requested) { requested } else { PROTOCOL_VERSIONS[0] };
            rpc_result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "content-calendar", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Local content calendar for planning social posts across projects. \
                        Call list_projects first to get a project_id, then list_categories for that project \
                        before creating posts that use a category."
                }),
            )
        }
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, json!({ "tools": tools() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(store, name, &args) {
                Ok(v) => rpc_result(
                    id,
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap() }], "isError": false }),
                ),
                Err(Error::NotFound(m)) if m.starts_with("unknown tool") => rpc_error(id, -32602, &m),
                Err(e) => rpc_result(id, json!({ "content": [{ "type": "text", "text": e.to_string() }], "isError": true })),
            }
        }
        _ => rpc_error(id, -32601, &format!("method not found: {method}")),
    };
    Response::json(200, &reply)
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn id_arg(args: &Value, key: &str) -> Result<i64, Error> {
    args.get(key).and_then(Value::as_i64).ok_or_else(|| Error::BadRequest(format!("{key} (integer) is required")))
}

fn call(store: &Store, name: &str, args: &Value) -> Result<Value, Error> {
    let s = |k: &str| args.get(k).and_then(Value::as_str);
    Ok(match name {
        "list_projects" => json!(store.list_projects()?),
        "create_project" => json!(store.create_project(s("name").unwrap_or(""))?),
        "list_posts" => json!(store.list_posts(&filter_from_json(args)?)?),
        "create_post" => json!(store.create_post(args)?),
        "update_post" => json!(store.update_post(id_arg(args, "id")?, args)?),
        "delete_post" => {
            let id = id_arg(args, "id")?;
            store.delete_post(id)?;
            json!({ "deleted": id })
        }
        "list_categories" => json!(store.list_categories(args.get("project_id").and_then(Value::as_i64))?),
        "set_category" => {
            if args.get("delete").and_then(Value::as_bool) == Some(true) {
                let id = id_arg(args, "id")?;
                store.delete_category(id)?;
                json!({ "deleted": id })
            } else if let Some(id) = args.get("id").and_then(Value::as_i64) {
                json!(store.update_category(id, s("name"), s("color"))?)
            } else {
                json!(store.create_category(id_arg(args, "project_id")?, s("name").unwrap_or(""), s("color"))?)
            }
        }
        _ => return Err(Error::NotFound(format!("unknown tool: {name}"))),
    })
}

fn tools() -> Value {
    let platforms = json!({ "type": "array", "items": { "type": "string", "enum": PLATFORMS }, "minItems": 1, "uniqueItems": true,
        "description": "Every platform the post goes out on, e.g. [\"linkedin\", \"x\"]. Replaces the whole set on update." });
    let platform = json!({ "type": "string", "enum": PLATFORMS, "description": "Deprecated single-platform form; same as platforms: [value]." });
    let status = json!({ "type": "string", "enum": STATUSES,
        "description": "draft = idea/being written, scheduled = ready and booked for its date, posted = already published." });
    let date = json!({ "type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$", "description": "Calendar day, YYYY-MM-DD." });
    let time = json!({ "type": ["string", "null"], "pattern": "^\\d{2}:\\d{2}$", "description": "Optional 24h local time, HH:MM. null clears it." });
    let category = json!({ "type": ["integer", "null"], "description": "Optional category id from list_categories; must belong to the same project. null clears it." });
    let str_or_list = |desc: &str, items: Value| json!({
        "description": desc,
        "oneOf": [{ "type": "array", "items": items }, { "type": "string" }]
    });
    json!([
        {
            "name": "list_projects",
            "description": "List all projects (each has id, name, created_at). Posts and categories belong to a project, so call this first to get a project_id.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "create_project",
            "description": "Create a new project (e.g. a product, client or personal brand) to group posts and categories. Returns the created project.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Project name." }
            }, "required": ["name"], "additionalProperties": false }
        },
        {
            "name": "list_posts",
            "description": "List planned posts, ordered by date then time. All filters are optional and combine with AND. Use month for a calendar month or from/to for an inclusive date range.",
            "inputSchema": { "type": "object", "properties": {
                "project_id": { "type": "integer", "description": "Only posts in this project." },
                "month": { "type": "string", "pattern": "^\\d{4}-\\d{2}$", "description": "Calendar month, YYYY-MM." },
                "from": { "type": "string", "description": "Inclusive start date, YYYY-MM-DD." },
                "to": { "type": "string", "description": "Inclusive end date, YYYY-MM-DD." },
                "platform": str_or_list("One platform or several (array or comma-separated string). A post matches if any of its platforms is listed.", json!({ "type": "string", "enum": PLATFORMS })),
                "status": str_or_list("One status or several (array or comma-separated string).", json!({ "type": "string", "enum": STATUSES })),
                "category_id": { "type": "integer", "description": "Only posts in this category." }
            }, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "create_post",
            "description": "Add a post to the calendar. description holds the post body or notes (multi-line text, required). Status defaults to draft. Returns the created post with its id.",
            "inputSchema": { "type": "object", "properties": {
                "project_id": { "type": "integer", "description": "Project id from list_projects." },
                "title": { "type": "string", "description": "Short title shown on the calendar card." },
                "description": { "type": "string", "description": "Post body, draft copy or notes. Multi-line text. Required." },
                "date": date, "time": time, "platforms": platforms, "platform": platform, "status": status, "category_id": category
            }, "required": ["project_id", "title", "description", "date", "platforms"], "additionalProperties": false }
        },
        {
            "name": "update_post",
            "description": "Change an existing post. Only the fields you pass are changed; pass null for time or category_id to clear them. Use this to reschedule (date/time) or to mark a post scheduled/posted.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "integer", "description": "Post id." },
                "project_id": { "type": "integer", "description": "Move the post to another project (clear category_id if it belongs to the old one)." },
                "title": { "type": "string" },
                "description": { "type": "string", "description": "Post body or notes. Cannot be empty." },
                "date": date, "time": time, "platforms": platforms, "platform": platform, "status": status, "category_id": category
            }, "required": ["id"], "additionalProperties": false }
        },
        {
            "name": "delete_post",
            "description": "Permanently delete a post by id.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "integer", "description": "Post id." }
            }, "required": ["id"], "additionalProperties": false },
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "list_categories",
            "description": "List categories (id, project_id, name, color hex). Categories are optional per-project tags shown as coloured dots on posts.",
            "inputSchema": { "type": "object", "properties": {
                "project_id": { "type": "integer", "description": "Only categories of this project. Omit for all." }
            }, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "set_category",
            "description": "Create, update or delete a category. Without id: creates one in project_id (name required). With id: renames and/or recolours it. With id and delete=true: deletes it (posts using it keep existing, uncategorised).",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "integer", "description": "Existing category id to update or delete. Omit to create." },
                "project_id": { "type": "integer", "description": "Required when creating." },
                "name": { "type": "string", "description": "Category name. Required when creating." },
                "color": { "type": "string", "pattern": "^#?[0-9a-fA-F]{6}$", "description": "Hex colour, e.g. #4f8cff. Defaults to grey when creating." },
                "delete": { "type": "boolean", "description": "Set true with id to delete the category." }
            }, "additionalProperties": false }
        }
    ])
}
