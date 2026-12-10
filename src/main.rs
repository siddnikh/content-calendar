use content_calendar::{api, db::Store, guides::Guides};
use std::io::Read;
use tiny_http::{Header, Server};

const MAX_BODY: u64 = 1 << 20;

fn local_authority(v: &str) -> bool {
    let host = v.trim_start_matches("http://").trim_start_matches("https://");
    let host = host.rsplit_once(':').map_or(host, |(h, p)| if p.bytes().all(|b| b.is_ascii_digit()) { h } else { host });
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn main() {
    let port: u16 = std::env::var("CALENDAR_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(4747);
    let db_path = std::env::var("CALENDAR_DB")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/data/calendar.db").to_string());
    let store = Store::open(&db_path).unwrap_or_else(|e| panic!("cannot open {db_path}: {e}"));
    let app = api::App { store, guides: Guides::from_env() };
    let server = Server::http(("127.0.0.1", port)).unwrap_or_else(|e| panic!("cannot bind 127.0.0.1:{port}: {e}"));
    println!("content-calendar running at http://127.0.0.1:{port}  (MCP: http://127.0.0.1:{port}/mcp, db: {db_path}, guides: {})", app.guides.dir.display());

    // Single-threaded on purpose: one SQLite connection, no locking, and plenty fast for one person.
    for mut req in server.incoming_requests() {
        let header = |name: &'static str| {
            req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
        };
        // Reject DNS-rebinding and cross-site requests: only pages served from localhost may call us.
        let allowed = header("Host").is_none_or(|h| local_authority(&h))
            && header("Origin").is_none_or(|o| local_authority(&o));
        let resp = if !allowed {
            api::Response::json(403, &serde_json::json!({ "error": "forbidden origin" }))
        } else {
            let mut body = String::new();
            match req.as_reader().take(MAX_BODY).read_to_string(&mut body) {
                Ok(_) => api::handle(&app, req.method().as_str(), req.url(), &body),
                Err(_) => api::Response::json(400, &serde_json::json!({ "error": "body must be UTF-8" })),
            }
        };
        let out = tiny_http::Response::from_data(resp.body)
            .with_status_code(resp.status)
            .with_header(Header::from_bytes("Content-Type", resp.content_type).unwrap())
            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
        let _ = req.respond(out);
    }
}
