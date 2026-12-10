use crate::db::{platforms_json, Error, PostFilter, Store};
use crate::mcp;
use serde_json::{json, Value};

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

pub fn handle(store: &Store, method: &str, url: &str, body: &str) -> Response {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    match route(store, method, path, query, body) {
        Ok(r) => r,
        Err(e) => error_response(&e),
    }
}

fn route(store: &Store, method: &str, path: &str, query: &str, body: &str) -> Result<Response, Error> {
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let r = match (method, segs.as_slice()) {
        ("GET", [""]) => Response::asset("text/html; charset=utf-8", INDEX_HTML),
        ("GET", ["app.css"]) => Response::asset("text/css; charset=utf-8", APP_CSS),
        ("GET", ["app.js"]) => Response::asset("text/javascript; charset=utf-8", APP_JS),
        ("GET", ["icons.js"]) => Response::asset("text/javascript; charset=utf-8", ICONS_JS),

        ("POST", ["mcp"]) => return Ok(mcp::handle(store, body)),
        // No server-initiated SSE stream; the spec allows 405 here.
        (_, ["mcp"]) => Response::empty(405),

        ("GET", ["api", "platforms"]) => return ok(200, platforms_json()),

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
        ("PATCH" | "PUT", ["api", "posts", id]) => {
            return ok(200, store.update_post(parse_id(id)?, &parse_body(body)?)?)
        }
        ("DELETE", ["api", "posts", id]) => {
            let id = parse_id(id)?;
            store.delete_post(id)?;
            return ok(200, json!({ "deleted": id }));
        }

        ("GET", ["api", "categories"]) => {
            let pid = query_pairs(query).into_iter().find(|(k, _)| k == "project_id").map(|(_, v)| v);
            let pid = pid.filter(|s| !s.is_empty()).map(|s| parse_id(&s)).transpose()?;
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
