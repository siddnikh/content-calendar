use crate::api::{self, filter_from_json, App, Response};
use crate::db::{Error, PLATFORMS, STATUSES};
use crate::ics;
use serde_json::{json, Value};

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26"];

const RESOURCE_PREFIX: &str = "guide:///";

pub fn handle(app: &App, body: &str) -> Response {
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
                    "capabilities": { "tools": { "listChanged": false }, "resources": { "listChanged": false } },
                    "serverInfo": { "name": "content-calendar", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Local content calendar for planning social posts across projects. \
                        Call list_projects first to get a project_id, then list_categories for that project \
                        before creating posts that use a category. Writing guides (style rules, frameworks) \
                        come from list_guides/get_guide; read them before drafting. Tag the parts of a post \
                        with annotate_post by quoting its exact text, then run check_post."
                }),
            )
        }
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, json!({ "tools": tools() })),
        "resources/list" => {
            let resources: Vec<Value> = app.guides.list().into_iter().map(|g| json!({
                "uri": format!("{RESOURCE_PREFIX}{}", g.file),
                "name": g.name,
                "title": g.title,
                "mimeType": "text/markdown",
                "size": g.bytes,
            })).collect();
            rpc_result(id, json!({ "resources": resources }))
        }
        "resources/templates/list" => rpc_result(id, json!({ "resourceTemplates": [] })),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match uri.strip_prefix(RESOURCE_PREFIX).map(|n| app.guides.get(n)) {
                Some(Ok((_, text))) => rpc_result(id, json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": text }] })),
                Some(Err(e)) => rpc_error(id, -32002, &e.to_string()),
                None => rpc_error(id, -32002, &format!("unknown resource: {uri}")),
            }
        }
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(app, name, &args) {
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

fn call(app: &App, name: &str, args: &Value) -> Result<Value, Error> {
    let store = &app.store;
    let s = |k: &str| args.get(k).and_then(Value::as_str);
    Ok(match name {
        "list_projects" => json!(store.list_projects()?),
        "create_project" => json!(store.create_project(s("name").unwrap_or(""))?),
        "list_posts" => json!(store.list_posts(&filter_from_json(args)?)?),
        "create_post" => json!(store.create_post(args)?),
        "update_post" => api::update_post(store, id_arg(args, "id")?, args)?,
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
        "list_guides" => api::guides_json(&app.guides),
        "get_guide" => {
            let (info, content) = app.guides.get(s("name").unwrap_or(""))?;
            json!({ "name": info.name, "title": info.title, "content": content })
        }
        "list_frameworks" => api::frameworks_json(&app.guides),
        "annotate_post" => api::annotate(app, id_arg(args, "post_id")?, args)?,
        "list_annotations" => json!(store.list_annotations(id_arg(args, "post_id")?)?),
        "remove_annotation" => json!({ "deleted": store.delete_annotation(id_arg(args, "id")?)? }),
        "check_post" => {
            let min = args.get("min_frameworks").and_then(Value::as_u64).map(|m| m as usize);
            api::check_post(app, id_arg(args, "post_id")?, min)?
        }
        "export_calendar" => {
            let posts = match args.get("post_ids").and_then(Value::as_array) {
                Some(ids) => ids
                    .iter()
                    .map(|v| v.as_i64().ok_or_else(|| Error::BadRequest("post_ids must be integers".into())))
                    .map(|id| id.and_then(|id| store.get_post(id)))
                    .collect::<Result<Vec<_>, _>>()?,
                None => store.list_posts(&filter_from_json(args)?)?,
            };
            let alarms = match args.get("alarms") {
                None | Some(Value::Null) => ics::DEFAULT_ALARMS.to_vec(),
                Some(Value::Array(a)) => a
                    .iter()
                    .map(|v| v.as_u64().filter(|m| *m <= 10080).map(|m| m as u32))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| Error::BadRequest("alarms must be minutes from 0 to 10080".into()))?,
                Some(_) => return Err(Error::BadRequest("alarms must be an array of minutes".into())),
            };
            let events: Vec<Value> = posts.iter().map(|p| json!({
                "post_id": p.id,
                "uid": format!("post-{}@content-calendar", p.id),
                "summary": ics::summary(p),
                "date": p.date,
                "time": p.time,
                "all_day": p.time.is_none(),
                "duration_minutes": if p.time.is_some() { 15 } else { 1440 },
                "description": p.description,
                "status": p.status,
                "reminders_minutes_before": alarms,
            })).collect();
            json!({ "events": events, "ics": ics::calendar(&posts, &alarms) })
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
            "description": "Change an existing post. Only the fields you pass are changed; pass null for time or category_id to clear them. Use this to reschedule (date/time) or to mark a post scheduled/posted. When description changes, annotations follow their quoted text; any whose quote no longer appears are deleted and listed in dropped_annotations, so re-tag those.",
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
        },
        {
            "name": "list_guides",
            "description": "List the writing guides (Markdown files such as style rules, frameworks or a story library) in the configured guides directory. Read the relevant ones with get_guide before drafting or reviewing a post.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "get_guide",
            "description": "Return the full Markdown text of one guide by name, as listed by list_guides (with or without .md, any case).",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Guide name, e.g. RULES or FRAMEWORKS." }
            }, "required": ["name"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "list_frameworks",
            "description": "Structured post frameworks from FRAMEWORKS.md in the guides directory: key, name, description and parts (label and colour). Use the key and a part label with annotate_post. A framework with an empty parts list accepts any part label. min_frameworks is the default target for check_post.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "annotate_post",
            "description": "Tag parts of a post's description with framework parts, shown as coloured boxes in the calendar preview. Quote the exact text of each part (copy it from the description; a span inside one paragraph works best). The server finds the character offsets; if the quote appears more than once, pass occurrence (1-based). All-or-nothing: on any error nothing is saved and the message says which item failed and why. Re-tagging an identical span is a no-op. Returns created plus the post's full annotation list.",
            "inputSchema": { "type": "object", "properties": {
                "post_id": { "type": "integer" },
                "annotations": { "type": "array", "minItems": 1, "items": { "type": "object", "properties": {
                    "framework": { "type": "string", "description": "Framework key, name or number from list_frameworks." },
                    "part": { "type": "string", "description": "Part label from that framework." },
                    "quote": { "type": "string", "description": "Exact text of the part as it appears in the description." },
                    "occurrence": { "type": "integer", "minimum": 1, "description": "Which match of quote, when it appears more than once." },
                    "color": { "type": "string", "description": "Optional override: palette name or #rrggbb. Defaults to the part's colour." }
                }, "required": ["framework", "part", "quote"], "additionalProperties": false } }
            }, "required": ["post_id", "annotations"], "additionalProperties": false }
        },
        {
            "name": "list_annotations",
            "description": "List a post's annotations: id, start/end character offsets (Unicode code points) into the description, quote, occurrence, framework key, part and colour.",
            "inputSchema": { "type": "object", "properties": {
                "post_id": { "type": "integer" }
            }, "required": ["post_id"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "remove_annotation",
            "description": "Delete one annotation by id (from list_annotations). Returns the deleted annotation.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "integer", "description": "Annotation id." }
            }, "required": ["id"], "additionalProperties": false },
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "export_calendar",
            "description": "Calendar events for posts, so you can put reminders in the user's own calendar (Google, Apple, Outlook) with whatever calendar tools you have. Returns events (summary, date, local time, description, reminder offsets, and a stable uid per post to find and update an event you created earlier) plus the same events as an iCalendar file in ics. Pass post_ids, or the same filters as list_posts. Times are the post's local wall-clock time.",
            "inputSchema": { "type": "object", "properties": {
                "post_ids": { "type": "array", "items": { "type": "integer" }, "description": "Specific posts. Omit to use the filters." },
                "project_id": { "type": "integer" },
                "from": date.clone(), "to": date.clone(),
                "status": str_or_list("Statuses to include, e.g. [\"draft\", \"scheduled\"].", json!({ "type": "string", "enum": STATUSES })),
                "alarms": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 10080 }, "description": "Reminders, in minutes before the post. Default [60, 0]." }
            }, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "check_post",
            "description": "Mechanical checks on a saved post: which frameworks are tagged and whether there are at least min_frameworks (with any untagged parts), where the feed's see-more fold falls and the text above it, paragraphs that run past 4 lines on a phone, and any words from the guides' banned_words.txt. passes is true when all of those are clean. The word list is crude; tone and connotation still need your own line-by-line judgement.",
            "inputSchema": { "type": "object", "properties": {
                "post_id": { "type": "integer" },
                "min_frameworks": { "type": "integer", "minimum": 0, "description": "Frameworks required. Defaults to the value list_frameworks reports." }
            }, "required": ["post_id"], "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        }
    ])
}
