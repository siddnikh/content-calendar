use crate::api::App;
use crate::guides::Guides;
use crate::{api, db::Store};
use serde_json::{json, Value};
use std::path::PathBuf;

fn app_with(store: Store, guides: PathBuf) -> App {
    App { store, guides: Guides { dir: guides } }
}

/// Wraps a store with an empty guides directory, so these tests never read the real one.
fn app(store: Store) -> App {
    app_with(store, std::env::temp_dir().join("cc-no-guides-here"))
}

fn call(app: &App, method: &str, url: &str, body: Value) -> (u16, Value) {
    let r = api::handle(app, method, url, &body.to_string());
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
    let s = app(Store::open_in_memory().unwrap());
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

fn rpc(s: &App, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let r = api::handle(s, "POST", "/mcp", &body.to_string());
    assert_eq!(r.status, 200);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!((v["jsonrpc"].as_str(), v["id"].as_i64()), (Some("2.0"), Some(7)));
    v
}

#[test]
fn mcp_tools() {
    let s = app(Store::open_in_memory().unwrap());
    let init = rpc(&s, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let note = api::handle(&s, "POST", "/mcp", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(note.status, 202);

    let list = rpc(&s, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["list_projects", "create_project", "list_posts", "create_post", "update_post", "delete_post",
        "list_categories", "set_category", "list_guides", "get_guide", "list_frameworks", "annotate_post",
        "list_annotations", "remove_annotation", "export_calendar", "check_post"]);
    assert!(list["result"]["tools"].as_array().unwrap().iter().all(|t| t["inputSchema"]["type"] == "object"));

    let made = rpc(&s, "tools/call", json!({"name": "create_post", "arguments": {
        "project_id": 1, "title": "Ship it", "description": "Announce v1", "date": "2026-12-11", "platform": "bluesky"}}));
    assert_eq!(made["result"]["isError"], false);
    let post: Value = serde_json::from_str(made["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(post["platforms"], json!(["bluesky"]));
    assert_eq!(s.store.list_posts(&Default::default()).unwrap().len(), 1);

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
    let s = app(Store::open_in_memory().unwrap());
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

const SAMPLE_FRAMEWORKS: &str = "# Frameworks

Intro text that is not a framework.

## 1. Opening Line (hook)
Say the result first.
Parts: The claim (purple), The tease (red), The cut (yellow).

## 2. Proof Point
Parts: Number (green), Source (#123abc)

## 3. Short Blocks (format)
Keep paragraphs short.
Parts: label each block with its line count (1 line, 3 lines, ...), colours cycling purple, red.

## Notes
Not a framework: no number and no Parts line.
";

fn guides_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cc-guides-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("FRAMEWORKS.md"), SAMPLE_FRAMEWORKS).unwrap();
    std::fs::write(dir.join("STYLE.md"), "# House style\n\nBe brief.\n").unwrap();
    std::fs::write(dir.join("banned_words.txt"), "# one per line\nawful\ncan't\nnot great\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a guide").unwrap();
    dir
}

#[test]
fn parses_frameworks() {
    let f = crate::guides::parse_frameworks(SAMPLE_FRAMEWORKS);
    let keys: Vec<&str> = f.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, ["opening-line", "proof-point", "short-blocks"]);
    assert_eq!((f[0].number, f[0].tag.as_deref(), f[0].description.as_str()), (Some(1), Some("hook"), "Say the result first."));
    let parts: Vec<(&str, &str)> = f[0].parts.iter().map(|p| (p.label.as_str(), p.color.as_str())).collect();
    assert_eq!(parts, [("The claim", "#8b5cf6"), ("The tease", "#ef4444"), ("The cut", "#eab308")]);
    assert_eq!(f[1].parts[1].color, "#123abc");
    assert!(f[2].parts.is_empty(), "prose in the Parts line makes it free-form");
}

fn post_with(s: &App, description: &str) -> i64 {
    let (st, p) = call(s, "POST", "/api/posts",
        json!({"project_id": 1, "title": "t", "description": description, "date": "2026-12-01", "platforms": ["linkedin"]}));
    assert_eq!(st, 201, "{p}");
    p["id"].as_i64().unwrap()
}

#[test]
fn annotate_resolves_quotes() {
    let s = app_with(Store::open_in_memory().unwrap(), guides_dir("annotate"));
    let text = "🚀 We shipped it.\n\nWe shipped it again, twice as fast.\n\nHere’s how:";
    let id = post_with(&s, text);
    let url = format!("/api/posts/{id}/annotations");

    let (st, err) = call(&s, "POST", &url, json!({"framework": "opening-line", "part": "The claim", "quote": "We shipped it"}));
    assert_eq!(st, 400);
    assert!(err["error"].as_str().unwrap().contains("appears 2 times"), "{err}");

    let (st, v) = call(&s, "POST", &url, json!({"annotations": [
        {"framework": "Opening Line", "part": "the claim", "quote": "We shipped it", "occurrence": 2},
        {"framework": "1", "part": "The cut", "quote": "Here's how:"},
        {"framework": "short-blocks", "part": "2 lines", "quote": "🚀 We shipped it."},
    ]}));
    assert_eq!(st, 201, "{v}");
    let c = &v["created"];
    // Offsets count code points: the rocket is one char.
    assert_eq!((c[0]["start"].as_u64(), c[0]["end"].as_u64(), c[0]["occurrence"].as_u64()), (Some(18), Some(31), Some(2)));
    assert_eq!((c[0]["part"].as_str(), c[0]["color"].as_str()), (Some("The claim"), Some("#8b5cf6")));
    assert_eq!(c[1]["quote"], "Here’s how:", "fuzzy match stores the real text");
    assert_eq!(c[2]["color"], "#8b5cf6", "free-form parts take the first palette colour");
    let chars: Vec<char> = text.chars().collect();
    assert_eq!(chars[18..31].iter().collect::<String>(), "We shipped it");

    let (st, again) = call(&s, "POST", &url, json!({"framework": "opening-line", "part": "The claim", "quote": "We shipped it", "occurrence": 2}));
    assert_eq!(st, 201);
    assert_eq!(again["created"][0]["id"], c[0]["id"], "identical box is not duplicated");
    assert_eq!(again["annotations"].as_array().unwrap().len(), 3);

    let (st, err) = call(&s, "POST", &url, json!({"annotations": [
        {"framework": "opening-line", "part": "The claim", "quote": "twice as fast"},
        {"framework": "opening-line", "part": "Nope", "quote": "twice"},
        {"framework": "missing", "part": "x", "quote": "twice"},
        {"framework": "proof-point", "part": "Number", "quote": "not in the text"},
        {"framework": "opening-line", "part": "The claim", "quote": "We shipped it", "occurrence": 3},
    ]}));
    assert_eq!(st, 400);
    let e = err["error"].as_str().unwrap();
    for needle in ["annotation 2: framework 'opening-line' has no part 'Nope'", "annotation 3: unknown framework", "annotation 4: quote", "annotation 5: occurrence 3 is out of range"] {
        assert!(e.contains(needle), "missing {needle:?} in {e}");
    }
    assert_eq!(s.store.list_annotations(id).unwrap().len(), 3, "all-or-nothing");
}

#[test]
fn annotations_follow_edits_and_report_drops() {
    let s = app_with(Store::open_in_memory().unwrap(), guides_dir("edits"));
    let id = post_with(&s, "Alpha line.\n\nBeta line.\n\nGamma line.");
    let (_, v) = call(&s, "POST", &format!("/api/posts/{id}/annotations"), json!({"annotations": [
        {"framework": "opening-line", "part": "The claim", "quote": "Alpha line."},
        {"framework": "opening-line", "part": "The tease", "quote": "Beta line."},
        {"framework": "proof-point", "part": "Number", "quote": "Gamma line."},
    ]}));
    let beta = v["created"][1]["id"].as_i64().unwrap();

    let (st, up) = call(&s, "PATCH", &format!("/api/posts/{id}"), json!({"title": "same text"}));
    assert_eq!(st, 200);
    assert_eq!(up["dropped_annotations"], json!([]));

    let (_, up) = call(&s, "PATCH", &format!("/api/posts/{id}"),
        json!({"description": "New opener.\n\nAlpha line.\n\nGamma line, edited.\n\nGamma line."}));
    let dropped = up["dropped_annotations"].as_array().unwrap();
    assert_eq!(dropped.len(), 1);
    assert_eq!((dropped[0]["id"].as_i64(), dropped[0]["quote"].as_str()), (Some(beta), Some("Beta line.")));
    let anns = s.store.list_annotations(id).unwrap();
    let got: Vec<(&str, usize, usize, usize)> = anns.iter().map(|a| (a.quote.as_str(), a.start, a.end, a.occurrence)).collect();
    assert_eq!(got, [("Alpha line.", 13, 24, 1), ("Gamma line.", 47, 58, 1)]);

    let (_, up) = call(&s, "PATCH", &format!("/api/posts/{id}"), json!({"description": "Gamma line. Alpha line. Gamma line."}));
    assert_eq!(up["dropped_annotations"], json!([]));
    let a: Vec<(usize, usize)> = s.store.list_annotations(id).unwrap().iter().map(|a| (a.start, a.occurrence)).collect();
    assert_eq!(a, [(12, 1), (24, 2)], "Gamma re-anchors to the match nearest its old place");

    let (st, del) = call(&s, "DELETE", &format!("/api/annotations/{}", anns[0].id), json!(null));
    assert_eq!((st, del["deleted"]["quote"].as_str()), (200, Some("Alpha line.")));
    let (st, _) = call(&s, "DELETE", &format!("/api/annotations/{}", anns[0].id), json!(null));
    assert_eq!(st, 404);
    s.store.delete_post(id).unwrap();
    assert!(s.store.list_annotations(id).unwrap().is_empty(), "annotations cascade with the post");
}

#[test]
fn check_post_reports() {
    let s = app_with(Store::open_in_memory().unwrap(), guides_dir("check"));
    let long = "word ".repeat(55);
    let text = format!("I can't believe this.\nSecond line.\nThird line.\nFourth line is below the fold.\n\n{long}\n\nAwful ending.");
    let id = post_with(&s, &text);
    call(&s, "POST", &format!("/api/posts/{id}/annotations"), json!({"annotations": [
        {"framework": "opening-line", "part": "The claim", "quote": "I can't believe this."},
        {"framework": "proof-point", "part": "Number", "quote": "Second line."},
    ]}));
    let (st, c) = call(&s, "GET", &format!("/api/posts/{id}/check"), json!(null));
    assert_eq!(st, 200);
    assert_eq!(c["passes"], false);
    assert_eq!((c["frameworks"]["count"].as_u64(), c["frameworks"]["meets_min"].as_bool()), (Some(2), Some(false)));
    assert_eq!(c["frameworks"]["available"], 3);
    let used = &c["frameworks"]["used"][0];
    assert_eq!((used["key"].as_str(), used["missing_parts"].clone()), (Some("opening-line"), json!(["The tease", "The cut"])));
    assert_eq!((c["fold"]["offset"].as_u64(), c["fold"]["reason"].as_str()), (Some(46), Some("lines")));
    assert_eq!(c["fold"]["above_fold"], "I can't believe this.\nSecond line.\nThird line.");
    let blocks = c["long_blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 1, "the four-line opening block is allowed: {blocks:?}");
    assert_eq!((blocks[0]["start"].as_u64(), blocks[0]["lines"].as_u64()), (Some(79), Some(6)), "275 chars at 50 per line");
    let words: Vec<&str> = c["banned_words"]["hits"].as_array().unwrap().iter().map(|h| h["word"].as_str().unwrap()).collect();
    assert_eq!(words, ["can't", "awful"]);

    let (_, c) = call(&s, "GET", &format!("/api/posts/{id}/check?min_frameworks=2"), json!(null));
    assert_eq!(c["frameworks"]["meets_min"], true);

    let short = post_with(&s, "Short post.\nTwo lines.");
    let (_, c) = call(&s, "GET", &format!("/api/posts/{short}/check?min_frameworks=0"), json!(null));
    assert_eq!((c["fold"].clone(), c["passes"].as_bool()), (Value::Null, Some(true)));

    let by_chars = "x".repeat(300);
    assert_eq!(crate::text::fold(&by_chars).map(|f| (f.offset, f.reason)), Some((210, "chars")));
}

#[test]
fn guides_endpoints_and_mcp() {
    let dir = guides_dir("endpoints");
    let s = app_with(Store::open_in_memory().unwrap(), dir.clone());
    let (_, g) = call(&s, "GET", "/api/guides", json!(null));
    let names: Vec<&str> = g["guides"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["FRAMEWORKS", "STYLE"], "only .md files");
    assert_eq!(g["guides"][1]["title"], "House style");
    let (st, one) = call(&s, "GET", "/api/guides/style.md", json!(null));
    assert_eq!((st, one["content"].as_str()), (200, Some("# House style\n\nBe brief.\n")));
    for bad in ["../secrets", "notes", "%2E%2E%2Fetc%2Fpasswd", "nope"] {
        let (st, _) = call(&s, "GET", &format!("/api/guides/{bad}"), json!(null));
        assert_eq!(st, 404, "{bad}");
    }
    let (_, f) = call(&s, "GET", "/api/frameworks", json!(null));
    assert_eq!((f["source"].as_str(), f["min_frameworks"].as_u64()), (Some("FRAMEWORKS.md"), Some(3)));
    assert_eq!(f["frameworks"].as_array().unwrap().len(), 3);
    assert_eq!(f["palette"]["purple"], "#8b5cf6");

    let tool = |name: &str, args: Value| -> Value {
        let r = rpc(&s, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], false, "{name}: {r}");
        serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(tool("list_guides", json!({}))["guides"].as_array().unwrap().len(), 2);
    assert_eq!(tool("get_guide", json!({"name": "STYLE"}))["title"], "House style");
    assert_eq!(tool("list_frameworks", json!({}))["frameworks"][0]["key"], "opening-line");
    let id = post_with(&s, "Hook here.\n\nBody.");
    let made = tool("annotate_post", json!({"post_id": id, "annotations": [{"framework": "opening-line", "part": "The claim", "quote": "Hook here."}]}));
    let aid = made["created"][0]["id"].as_i64().unwrap();
    assert_eq!(tool("list_annotations", json!({"post_id": id})).as_array().unwrap().len(), 1);
    assert_eq!(tool("check_post", json!({"post_id": id, "min_frameworks": 1}))["passes"], true);
    let up = tool("update_post", json!({"id": id, "description": "Different.\n\nBody."}));
    assert_eq!(up["dropped_annotations"][0]["id"].as_i64(), Some(aid));
    let made = tool("annotate_post", json!({"post_id": id, "annotations": [{"framework": "opening-line", "part": "The claim", "quote": "Different."}]}));
    let aid = made["created"][0]["id"].as_i64().unwrap();
    assert_eq!(tool("remove_annotation", json!({"id": aid}))["deleted"]["id"].as_i64(), Some(aid));

    let init = rpc(&s, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert!(init["result"]["capabilities"]["resources"].is_object());
    let res = rpc(&s, "resources/list", json!({}));
    let uris: Vec<&str> = res["result"]["resources"].as_array().unwrap().iter().map(|r| r["uri"].as_str().unwrap()).collect();
    assert_eq!(uris, ["guide:///FRAMEWORKS.md", "guide:///STYLE.md"]);
    let read = rpc(&s, "resources/read", json!({"uri": "guide:///STYLE.md"}));
    assert_eq!(read["result"]["contents"][0]["text"], "# House style\n\nBe brief.\n");
    assert_eq!(rpc(&s, "resources/read", json!({"uri": "guide:///../x"}))["error"]["code"], -32002);

    let empty = app(Store::open_in_memory().unwrap());
    let (_, f) = call(&empty, "GET", "/api/frameworks", json!(null));
    assert_eq!((f["source"].clone(), f["frameworks"].clone()), (Value::Null, json!([])));
    let id = post_with(&empty, "Free text.");
    let (st, v) = call(&empty, "POST", &format!("/api/posts/{id}/annotations"), json!({"framework": "My Own Thing", "part": "Bit", "quote": "Free"}));
    assert_eq!((st, v["created"][0]["framework"].as_str()), (201, Some("my-own-thing")), "no framework file: anything goes");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn example_guides_parse() {
    let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/guides"));
    let g = Guides { dir };
    let f = g.frameworks();
    let summary: Vec<(&str, usize)> = f.iter().map(|f| (f.key.as_str(), f.parts.len())).collect();
    assert_eq!(summary, [("aida", 4), ("problem-agitate-solve", 3), ("before-after-bridge", 3), ("specific-numbers", 2), ("short-paragraphs", 0)]);
    assert_eq!(g.banned_words().len(), 6);
    assert_eq!(g.list().len(), 2);
}

fn unfold(ics: &str) -> String {
    ics.replace("\r\n ", "")
}

#[test]
fn calendar_export() {
    let s = app(Store::open_in_memory().unwrap());
    let long = "Hook, with; commas\nand a second line that is long enough to need folding past seventy-five octets: é è ü";
    let (_, timed) = call(&s, "POST", "/api/posts", json!({"project_id": 1, "title": "Launch", "description": long,
        "date": "2026-12-15", "time": "19:30", "platforms": ["linkedin", "x"], "status": "scheduled"}));
    let (_, untimed) = call(&s, "POST", "/api/posts", json!({"project_id": 1, "title": "Idea", "description": "Later",
        "date": "2026-12-16", "platforms": ["blog"]}));

    let r = api::handle(&s, "GET", "/calendar.ics", "");
    assert_eq!((r.status, r.content_type), (200, "text/calendar; charset=utf-8"));
    let raw = String::from_utf8(r.body).unwrap();
    assert!(raw.split("\r\n").all(|l| l.len() <= 75), "lines must be folded");
    let ics = unfold(&raw);
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(ics.matches("BEGIN:VEVENT").count(), 2);
    assert!(ics.contains(&format!("UID:post-{}@content-calendar", timed["id"])));
    assert!(ics.contains("DTSTART:20261215T193000\r\nDURATION:PT15M"));
    assert!(ics.contains("SUMMARY:Post on LinkedIn\\, X: Launch"));
    assert!(ics.contains("DESCRIPTION:Hook\\, with\\; commas\\nand a second line"));
    assert!(ics.contains("é è ü"));
    assert!(ics.contains("TRIGGER:-PT60M") && ics.contains("TRIGGER:PT0M"));
    assert!(ics.contains("DTSTART;VALUE=DATE:20261216\r\nDURATION:P1D"));
    assert!(ics.contains("TRIGGER:PT480M"), "all-day reminders count back from 9:00");

    let filtered = unfold(&String::from_utf8(api::handle(&s, "GET", "/calendar.ics?status=scheduled&alarms=30", "").body).unwrap());
    assert_eq!(filtered.matches("BEGIN:VEVENT").count(), 1);
    assert_eq!(filtered.matches("BEGIN:VALARM").count(), 1);
    assert!(filtered.contains("TRIGGER:-PT30M"));
    let silent = String::from_utf8(api::handle(&s, "GET", &format!("/api/posts/{}/ics?alarms=", untimed["id"]), "").body).unwrap();
    assert_eq!((silent.matches("BEGIN:VEVENT").count(), silent.matches("BEGIN:VALARM").count()), (1, 0));
    assert_eq!(api::handle(&s, "GET", "/calendar.ics?alarms=soon", "").status, 400);
    assert_eq!(api::handle(&s, "GET", "/api/posts/999/ics", "").status, 404);

    let out = rpc(&s, "tools/call", json!({"name": "export_calendar", "arguments": {"post_ids": [timed["id"]], "alarms": [120]}}));
    let v: Value = serde_json::from_str(out["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let e = &v["events"][0];
    assert_eq!((e["summary"].as_str(), e["time"].as_str(), e["all_day"].as_bool()), (Some("Post on LinkedIn, X: Launch"), Some("19:30"), Some(false)));
    assert_eq!(e["reminders_minutes_before"], json!([120]));
    assert!(unfold(v["ics"].as_str().unwrap()).contains("TRIGGER:-PT120M"));
    let all = rpc(&s, "tools/call", json!({"name": "export_calendar", "arguments": {"project_id": 1}}));
    let v: Value = serde_json::from_str(all["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v["events"].as_array().unwrap().len(), 2);
}
