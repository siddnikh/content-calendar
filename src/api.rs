use crate::db::{platforms_json, AnnotationSpec, Error, PostFilter, Store};
use crate::guides::{Framework, Guides, BANNED_WORDS_FILE, FRAMEWORKS_FILE, PALETTE};
use crate::{ics, mcp, text};
use serde_json::{json, Value};

pub struct App {
    pub store: Store,
    pub guides: Guides,
}

pub const DEFAULT_MIN_FRAMEWORKS: usize = 3;

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub fn json(status: u16, v: &Value) -> Self {
        Response { status, content_type: "application/json", body: v.to_string().into_bytes() }
    }
    fn asset(content_type: &'static str, body: &'static str) -> Self {
        Response { status: 200, content_type, body: body.as_bytes().to_vec() }
    }
    fn calendar(body: String) -> Self {
        Response { status: 200, content_type: "text/calendar; charset=utf-8", body: body.into_bytes() }
    }
    pub fn empty(status: u16) -> Self {
        Response { status, content_type: "text/plain", body: Vec::new() }
    }
}

const INDEX_HTML: &str = include_str!("../static/index.html");
const APP_CSS: &str = include_str!("../static/app.css");
const APP_JS: &str = include_str!("../static/app.js");
const ICONS_JS: &str = include_str!("../static/icons.js");

pub fn error_response(e: &Error) -> Response {
    let status = match e {
        Error::BadRequest(_) => 400,
        Error::NotFound(_) => 404,
        Error::Db(_) => 500,
    };
    Response::json(status, &json!({ "error": e.to_string() }))
}

fn ok<T: serde::Serialize>(status: u16, v: T) -> Result<Response, Error> {
    Ok(Response::json(status, &json!(v)))
}

fn parse_body(body: &str) -> Result<Value, Error> {
    if body.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(body).map_err(|e| Error::BadRequest(format!("invalid JSON: {e}")))
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn query_pairs(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_id(s: &str) -> Result<i64, Error> {
    s.parse().map_err(|_| Error::BadRequest(format!("invalid id '{s}'")))
}

fn opt_id(v: &Value, key: &str) -> Result<Option<i64>, Error> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_i64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
            .map(Some)
            .ok_or_else(|| Error::BadRequest(format!("{key} must be an integer"))),
    }
}

/// Accepts either a JSON array or a comma-separated string, so agents and query strings share one shape.
pub fn str_list(v: Option<&Value>) -> Option<Vec<String>> {
    match v? {
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_str().map(String::from)).collect()),
        Value::String(s) => Some(s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()),
        _ => None,
    }
}

pub fn filter_from_json(v: &Value) -> Result<PostFilter, Error> {
    Ok(PostFilter {
        project_id: opt_id(v, "project_id")?,
        month: str_field(v, "month").map(String::from),
        from: str_field(v, "from").map(String::from),
        to: str_field(v, "to").map(String::from),
        platform: str_list(v.get("platforms").or(v.get("platform"))),
        status: str_list(v.get("status")),
        category_id: opt_id(v, "category_id")?,
    })
}

pub fn handle(app: &App, method: &str, url: &str, body: &str) -> Response {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    match route(app, method, path, query, body) {
        Ok(r) => r,
        Err(e) => error_response(&e),
    }
}

/// Like query_get, but keeps an empty value ("alarms=" means no reminders).
fn query_get_raw(query: &str, key: &str) -> Option<String> {
    query_pairs(query).into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn query_get(query: &str, key: &str) -> Option<String> {
    query_pairs(query).into_iter().find(|(k, _)| k == key).map(|(_, v)| v).filter(|v| !v.is_empty())
}

fn route(app: &App, method: &str, path: &str, query: &str, body: &str) -> Result<Response, Error> {
    let store = &app.store;
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let r = match (method, segs.as_slice()) {
        ("GET", [""]) => Response::asset("text/html; charset=utf-8", INDEX_HTML),
        ("GET", ["app.css"]) => Response::asset("text/css; charset=utf-8", APP_CSS),
        ("GET", ["app.js"]) => Response::asset("text/javascript; charset=utf-8", APP_JS),
        ("GET", ["icons.js"]) => Response::asset("text/javascript; charset=utf-8", ICONS_JS),

        ("POST", ["mcp"]) => return Ok(mcp::handle(app, body)),
        // No server-initiated SSE stream; the spec allows 405 here.
        (_, ["mcp"]) => Response::empty(405),

        ("GET", ["api", "platforms"]) => return ok(200, platforms_json()),

        ("GET", ["calendar.ics"]) => {
            let q: serde_json::Map<String, Value> =
                query_pairs(query).into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            let posts = store.list_posts(&filter_from_json(&Value::Object(q))?)?;
            let alarms = ics::parse_alarms(query_get_raw(query, "alarms").as_deref())?;
            Response::calendar(ics::calendar(&posts, &alarms))
        }
        ("GET", ["api", "posts", id, "ics"]) => {
            let post = store.get_post(parse_id(id)?)?;
            let alarms = ics::parse_alarms(query_get_raw(query, "alarms").as_deref())?;
            Response::calendar(ics::calendar(&[post], &alarms))
        }

        ("GET", ["api", "projects"]) => return ok(200, store.list_projects()?),
        ("POST", ["api", "projects"]) => {
            let b = parse_body(body)?;
            return ok(201, store.create_project(str_field(&b, "name").unwrap_or(""))?);
        }
        ("GET", ["api", "projects", id]) => return ok(200, store.get_project(parse_id(id)?)?),
        ("PATCH" | "PUT", ["api", "projects", id]) => {
            let b = parse_body(body)?;
            return ok(200, store.rename_project(parse_id(id)?, str_field(&b, "name").unwrap_or(""))?);
        }
        ("DELETE", ["api", "projects", id]) => {
            let id = parse_id(id)?;
            store.delete_project(id)?;
            return ok(200, json!({ "deleted": id }));
        }

        ("GET", ["api", "posts"]) => {
            let q: serde_json::Map<String, Value> =
                query_pairs(query).into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            return ok(200, store.list_posts(&filter_from_json(&Value::Object(q))?)?);
        }
        ("POST", ["api", "posts"]) => return ok(201, store.create_post(&parse_body(body)?)?),
        ("GET", ["api", "posts", id]) => return ok(200, store.get_post(parse_id(id)?)?),
        ("PATCH" | "PUT", ["api", "posts", id]) => return ok(200, update_post(store, parse_id(id)?, &parse_body(body)?)?),
        ("GET", ["api", "posts", id, "annotations"]) => return ok(200, store.list_annotations(parse_id(id)?)?),
        ("POST", ["api", "posts", id, "annotations"]) => {
            return ok(201, annotate(app, parse_id(id)?, &parse_body(body)?)?);
        }
        ("GET", ["api", "posts", id, "check"]) => {
            let min = query_get(query, "min_frameworks").map(|m| parse_id(&m)).transpose()?;
            return ok(200, check_post(app, parse_id(id)?, min.map(|m| m.max(0) as usize))?);
        }
        ("GET", ["api", "annotations", id]) => return ok(200, store.get_annotation(parse_id(id)?)?),
        ("DELETE", ["api", "annotations", id]) => return ok(200, json!({ "deleted": store.delete_annotation(parse_id(id)?)? })),

        ("GET", ["api", "frameworks"]) => return ok(200, frameworks_json(&app.guides)),
        ("GET", ["api", "guides"]) => return ok(200, guides_json(&app.guides)),
        ("GET", ["api", "guides", name]) => {
            let (info, content) = app.guides.get(&percent_decode(name))?;
            return ok(200, json!({ "name": info.name, "file": info.file, "title": info.title, "content": content }));
        }
        ("DELETE", ["api", "posts", id]) => {
            let id = parse_id(id)?;
            store.delete_post(id)?;
            return ok(200, json!({ "deleted": id }));
        }

        ("GET", ["api", "categories"]) => {
            let pid = query_get(query, "project_id").map(|s| parse_id(&s)).transpose()?;
            return ok(200, store.list_categories(pid)?);
        }
        ("POST", ["api", "categories"]) => {
            let b = parse_body(body)?;
            let pid = opt_id(&b, "project_id")?.ok_or_else(|| Error::BadRequest("project_id is required".into()))?;
            return ok(201, store.create_category(pid, str_field(&b, "name").unwrap_or(""), str_field(&b, "color"))?);
        }
        ("GET", ["api", "categories", id]) => return ok(200, store.get_category(parse_id(id)?)?),
        ("PATCH" | "PUT", ["api", "categories", id]) => {
            let b = parse_body(body)?;
            return ok(200, store.update_category(parse_id(id)?, str_field(&b, "name"), str_field(&b, "color"))?);
        }
        ("DELETE", ["api", "categories", id]) => {
            let id = parse_id(id)?;
            store.delete_category(id)?;
            return ok(200, json!({ "deleted": id }));
        }

        _ => Response::json(404, &json!({ "error": "not found" })),
    };
    Ok(r)
}

/// The post plus `dropped_annotations`: boxes deleted because their quote no longer appears.
pub fn update_post(store: &Store, id: i64, patch: &Value) -> Result<Value, Error> {
    let (post, dropped) = store.update_post_reporting(id, patch)?;
    let mut v = json!(post);
    v["dropped_annotations"] = json!(dropped);
    Ok(v)
}

/// Body is one annotation `{framework, part, quote, occurrence?, color?}` or `{annotations: [...]}`.
pub fn annotate(app: &App, post_id: i64, body: &Value) -> Result<Value, Error> {
    let items = match body.get("annotations") {
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err(Error::BadRequest("annotations must be an array".into())),
        None => vec![body.clone()],
    };
    let specs: Vec<AnnotationSpec> = items
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            serde_json::from_value(v).map_err(|e| Error::BadRequest(format!("annotation {}: {e}", i + 1)))
        })
        .collect::<Result<_, _>>()?;
    let created = app.store.add_annotations(post_id, &specs, &app.guides.frameworks())?;
    Ok(json!({ "created": created, "annotations": app.store.list_annotations(post_id)? }))
}

pub fn frameworks_json(g: &Guides) -> Value {
    let palette: serde_json::Map<String, Value> =
        PALETTE.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    json!({
        "source": g.dir.join(FRAMEWORKS_FILE).exists().then_some(FRAMEWORKS_FILE),
        "min_frameworks": DEFAULT_MIN_FRAMEWORKS,
        "frameworks": g.frameworks(),
        "palette": palette,
    })
}

pub fn guides_json(g: &Guides) -> Value {
    json!({ "dir": g.dir.display().to_string(), "guides": g.list() })
}

pub fn check_post(app: &App, post_id: i64, min_frameworks: Option<usize>) -> Result<Value, Error> {
    let post = app.store.get_post(post_id)?;
    let anns = app.store.list_annotations(post_id)?;
    let defs = app.guides.frameworks();
    let min = min_frameworks.unwrap_or(DEFAULT_MIN_FRAMEWORKS);

    let mut used: Vec<Value> = Vec::new();
    let mut keys: Vec<&str> = anns.iter().map(|a| a.framework.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    for key in &keys {
        let def = Framework::find(&defs, key);
        let mut tagged: Vec<&str> = anns.iter().filter(|a| a.framework == *key).map(|a| a.part.as_str()).collect();
        tagged.sort_unstable();
        tagged.dedup();
        let missing: Vec<&str> = def
            .map(|f| f.parts.iter().map(|p| p.label.as_str()).filter(|l| !tagged.iter().any(|t| t.eq_ignore_ascii_case(l))).collect())
            .unwrap_or_default();
        used.push(json!({
            "key": key, "name": def.map_or(*key, |f| f.name.as_str()), "number": def.and_then(|f| f.number),
            "parts_tagged": tagged, "missing_parts": missing,
        }));
    }

    let fold = text::fold(&post.description);
    let long_blocks: Vec<text::Block> =
        text::blocks(&post.description).into_iter().filter(|b| b.lines > text::MAX_BLOCK_LINES).collect();
    let banned = app.guides.banned_words();
    let hits = text::find_words(&post.description, &banned);

    let mut issues = Vec::new();
    if keys.len() < min {
        issues.push(format!("{} of {} required frameworks tagged", keys.len(), min));
    }
    for b in &long_blocks {
        issues.push(format!("block at {}..{} runs about {} lines on a phone (max {})", b.start, b.end, b.lines, text::MAX_BLOCK_LINES));
    }
    for h in &hits {
        issues.push(format!("listed word \"{}\" at {}: ...{}...", h.word, h.start, h.context));
    }
    Ok(json!({
        "post_id": post_id,
        "passes": issues.is_empty(),
        "issues": issues,
        "frameworks": {
            "used": used, "count": keys.len(), "available": defs.len(),
            "min_frameworks": min, "meets_min": keys.len() >= min,
        },
        "fold": fold,
        "fold_rule": format!("about {} characters or {} lines, whichever comes first", text::FOLD_CHARS, text::FOLD_LINES),
        "long_blocks": long_blocks,
        "block_rule": format!("blocks over {} lines on a phone, estimated at {} characters per line", text::MAX_BLOCK_LINES, text::MOBILE_LINE_CHARS),
        "banned_words": {
            "source": (!banned.is_empty()).then_some(BANNED_WORDS_FILE),
            "hits": hits,
            "note": "A crude list match. It cannot judge tone or connotation; that review is the writer's job.",
        },
        "annotations": anns.len(),
    }))
}
