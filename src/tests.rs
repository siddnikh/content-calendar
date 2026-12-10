use crate::{api, db::Store};
use serde_json::{json, Value};

fn call(store: &Store, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = api::handle(store, method, url, &body.to_string());
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

#[test]
fn db_round_trip() {
    let path = std::env::temp_dir().join(format!("cc-test-{}.db", std::process::id()));
    let path = path.to_str().unwrap();
    let _ = std::fs::remove_file(path);
    {
        let s = Store::open(path).unwrap();
        assert_eq!(s.list_projects().unwrap()[0].name, "Example");
        let cat = s.create_category(1, "Launch", Some("4F8CFF")).unwrap();
        assert_eq!(cat.color, "#4f8cff");
        let p = s
            .create_post(&json!({"project_id": 1, "title": "Hello", "description": "line 1\nline 2",
                "date": "2026-12-24", "time": "09:30", "platform": "linkedin", "category_id": cat.id}))
            .unwrap();
        assert_eq!(p.status, "draft");
        let p = s.update_post(p.id, &json!({"time": null, "status": "scheduled"})).unwrap();
        assert_eq!((p.time, p.status.as_str(), p.description.as_str()), (None, "scheduled", "line 1\nline 2"));
    }
    let s = Store::open(path).unwrap();
    assert_eq!(s.list_projects().unwrap().len(), 1, "seed must not repeat on reopen");
    let posts = s.list_posts(&Default::default()).unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "Hello");
    s.delete_category(posts[0].category_id.unwrap()).unwrap();
    assert_eq!(s.get_post(posts[0].id).unwrap().category_id, None);
    assert!(!std::path::Path::new(&format!("{path}-wal")).exists());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn validation_errors() {
    let s = Store::open_in_memory().unwrap();
    let base = json!({"project_id": 1, "title": "t", "description": "d", "date": "2026-02-29", "platform": "x"});
    assert!(s.create_post(&base).is_err(), "2026 is not a leap year");
    let mut ok = base.clone();
    ok["date"] = json!("2028-02-29");
    assert!(s.create_post(&ok).is_ok());
    for (k, v) in [("platform", json!("myspace")), ("description", json!("  ")), ("time", json!("25:00")), ("status", json!("done"))] {
        let mut b = ok.clone();
        b[k] = v;
        assert!(s.create_post(&b).is_err(), "{k} should be rejected");
    }
}

#[test]
fn api_create_and_list() {
    let s = Store::open_in_memory().unwrap();
    let (st, proj) = call(&s, "POST", "/api/projects", json!({"name": "Side project"}));
    assert_eq!(st, 201);
    let pid = proj["id"].as_i64().unwrap();
    for (date, platform, status) in [("2026-12-01", "linkedin", "draft"), ("2026-12-15", "x", "posted"), ("2027-01-02", "linkedin", "scheduled")] {
        let (st, _) = call(&s, "POST", "/api/posts",
            json!({"project_id": pid, "title": "p", "description": "d", "date": date, "platform": platform, "status": status}));
        assert_eq!(st, 201);
    }
    let (_, all) = call(&s, "GET", &format!("/api/posts?project_id={pid}"), json!(null));
    assert_eq!(all.as_array().unwrap().len(), 3);
    let (_, dec) = call(&s, "GET", &format!("/api/posts?project_id={pid}&month=2026-12&platform=linkedin%2Cx"), json!(null));
    assert_eq!(dec.as_array().unwrap().len(), 2);
    let (_, range) = call(&s, "GET", "/api/posts?from=2026-12-10&to=2027-01-31&status=scheduled", json!(null));
    assert_eq!(range.as_array().unwrap().len(), 1);
    let (st, err) = call(&s, "POST", "/api/posts", json!({"project_id": pid, "title": "x"}));
    assert_eq!(st, 400);
    assert!(err["error"].is_string());
    let (st, _) = call(&s, "DELETE", "/api/posts/999", json!(null));
    assert_eq!(st, 404);
}

fn rpc(s: &Store, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let r = api::handle(s, "POST", "/mcp", &body.to_string());
    assert_eq!(r.status, 200);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!((v["jsonrpc"].as_str(), v["id"].as_i64()), (Some("2.0"), Some(7)));
    v
}

#[test]
fn mcp_tools() {
    let s = Store::open_in_memory().unwrap();
    let init = rpc(&s, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let note = api::handle(&s, "POST", "/mcp", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(note.status, 202);

    let list = rpc(&s, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["list_projects", "create_project", "list_posts", "create_post", "update_post", "delete_post", "list_categories", "set_category"]);
    assert!(list["result"]["tools"].as_array().unwrap().iter().all(|t| t["inputSchema"]["type"] == "object"));

    let made = rpc(&s, "tools/call", json!({"name": "create_post", "arguments": {
        "project_id": 1, "title": "Ship it", "description": "Announce v1", "date": "2026-12-11", "platform": "bluesky"}}));
    assert_eq!(made["result"]["isError"], false);
    let post: Value = serde_json::from_str(made["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(post["platforms"], json!(["bluesky"]));
    assert_eq!(s.list_posts(&Default::default()).unwrap().len(), 1);

    let bad = rpc(&s, "tools/call", json!({"name": "create_post", "arguments": {"project_id": 1}}));
    assert_eq!(bad["result"]["isError"], true);
    let unknown = rpc(&s, "tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn ids_are_not_reused() {
    let s = Store::open_in_memory().unwrap();
    let body = json!({"project_id": 1, "title": "t", "description": "d", "date": "2026-12-01", "platform": "x"});
    let a = s.create_post(&body).unwrap();
    s.delete_post(a.id).unwrap();
    assert_ne!(s.create_post(&body).unwrap().id, a.id);
}

#[test]
fn multiple_platforms() {
    let s = Store::open_in_memory().unwrap();
    let mk = |platforms: Value| {
        call(&s, "POST", "/api/posts", json!({"project_id": 1, "title": "t", "description": "d", "date": "2026-12-01", "platforms": platforms}))
    };
    let (st, a) = mk(json!(["LinkedIn", "x", "linkedin"]));
    assert_eq!(st, 201);
    assert_eq!(a["platforms"], json!(["linkedin", "x"]), "lower-cased, deduped, order kept");
    let (_, b) = mk(json!(["bluesky"]));
    let (st, _) = mk(json!([]));
    assert_eq!(st, 400, "at least one platform");
    let (st, _) = mk(json!(["x", "myspace"]));
    assert_eq!(st, 400);

    let ids = |url: &str| -> Vec<i64> {
        let (_, v) = call(&s, "GET", url, json!(null));
        v.as_array().unwrap().iter().map(|p| p["id"].as_i64().unwrap()).collect()
    };
    let (a, b) = (a["id"].as_i64().unwrap(), b["id"].as_i64().unwrap());
    assert_eq!(ids("/api/posts?platform=x"), [a]);
    assert_eq!(ids("/api/posts?platform=x,bluesky"), [a, b], "any selected platform matches, no duplicates");
    assert_eq!(ids("/api/posts?platforms=linkedin"), [a]);

    let (_, up) = call(&s, "PATCH", &format!("/api/posts/{a}"), json!({"title": "renamed"}));
    assert_eq!(up["platforms"], json!(["linkedin", "x"]), "untouched when not sent");
    let (_, up) = call(&s, "PATCH", &format!("/api/posts/{a}"), json!({"platform": "threads"}));
    assert_eq!(up["platforms"], json!(["threads"]), "legacy platform replaces the set");
    let (_, up) = call(&s, "PATCH", &format!("/api/posts/{a}"), json!({"platforms": ["youtube", "tiktok"]}));
    assert_eq!(up["platforms"], json!(["youtube", "tiktok"]));
}

#[test]
fn migrates_single_platform_database() {
    let path = std::env::temp_dir().join(format!("cc-migrate-{}.db", std::process::id()));
    let path = path.to_str().unwrap();
    let _ = std::fs::remove_file(path);
    {
        let c = rusqlite::Connection::open(path).unwrap();
        c.execute_batch(
            "CREATE TABLE project (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')));
             CREATE TABLE category (id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL REFERENCES project(id) ON DELETE CASCADE, name TEXT NOT NULL, color TEXT NOT NULL);
             CREATE TABLE post (id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL REFERENCES project(id) ON DELETE CASCADE,
                title TEXT NOT NULL, description TEXT NOT NULL, date TEXT NOT NULL, time TEXT,
                platform TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'draft',
                category_id INTEGER REFERENCES category(id) ON DELETE SET NULL,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')));
             CREATE INDEX post_project_date ON post(project_id, date);
             INSERT INTO project (name) VALUES ('Old');
             INSERT INTO category (project_id, name, color) VALUES (1, 'Launch', '#4f8cff');
             INSERT INTO post (project_id, title, description, date, platform, category_id)
                VALUES (1, 'a', 'd', '2026-01-01', 'linkedin', 1), (1, 'b', 'd', '2026-01-02', 'x', NULL);",
        )
        .unwrap();
    }
    for _ in 0..2 {
        let s = Store::open(path).unwrap();
        let posts = s.list_posts(&Default::default()).unwrap();
        let got: Vec<(&str, Vec<String>, Option<i64>)> =
            posts.iter().map(|p| (p.title.as_str(), p.platforms.clone(), p.category_id)).collect();
        assert_eq!(got, [("a", vec!["linkedin".into()], Some(1)), ("b", vec!["x".into()], None)]);
        assert_eq!(s.list_projects().unwrap().len(), 1, "no Example seed on an existing database");
    }
    let c = rusqlite::Connection::open(path).unwrap();
    let cols: i64 = c.query_row("SELECT count(*) FROM pragma_table_info('post') WHERE name = 'platform'", [], |r| r.get(0)).unwrap();
    assert_eq!(cols, 0);
    std::fs::remove_file(path).unwrap();
}
