# content-calendar

A tiny local content calendar for planning LinkedIn and other social posts across projects. One Rust binary serves a month-view web UI, a JSON REST API and an MCP endpoint for agents, all backed by a SQLite file that lives in this repo.

**Why this stack:** `tiny_http` (sync, no async runtime) + `rusqlite` (bundled SQLite) + `serde_json` is the smallest solid set for a single-user localhost tool: 4 direct crates, one ~2.6 MB binary, no build step for the frontend.

## Run

```sh
cargo run --release
# content-calendar running at http://127.0.0.1:4747
```

| Env var | Default | |
|---|---|---|
| `CALENDAR_PORT` | `4747` | Port (always bound to 127.0.0.1) |
| `CALENDAR_DB` | `<repo>/data/calendar.db` | Database path |

There is **no authentication**: the server binds to 127.0.0.1 only and rejects requests whose `Host`/`Origin` is not localhost (blocks other websites and DNS rebinding). Don't expose it on a network.

## Data and git

The database is `data/calendar.db` and is **committed to git** so your plan is versioned. Commit it after editing:

```sh
git add data/calendar.db && git commit -m "Update calendar"
```

SQLite runs in rollback-journal mode (not WAL), so every write lands in `calendar.db` itself and the committed file is always complete. `.gitattributes` marks it binary. There is no auto-commit.

The schema is created on first start. A fresh database gets one project called "Example"; delete it from the "…" menu next to the project switcher (or `DELETE /api/projects/1`).

## REST API

JSON in, JSON out. Errors return `{"error": "..."}` with status 400 or 404. Creates return 201.

| Method | Path | Notes |
|---|---|---|
| GET | `/api/projects` | |
| POST | `/api/projects` | `{"name"}` |
| GET / PATCH / DELETE | `/api/projects/:id` | PATCH `{"name"}`; DELETE removes its posts and categories |
| GET | `/api/posts` | Filters: `project_id`, `month=YYYY-MM`, `from`/`to=YYYY-MM-DD` (inclusive), `platform=linkedin,x`, `status=draft,scheduled`, `category_id` |
| POST | `/api/posts` | Required: `project_id, title, description, date, platform`. Optional: `time` (HH:MM), `status` (default `draft`), `category_id` |
| GET / PATCH / DELETE | `/api/posts/:id` | PATCH changes only the fields sent; `null` clears `time` / `category_id` |
| GET | `/api/categories` | `?project_id=` |
| POST | `/api/categories` | `{"project_id", "name", "color": "#4f8cff"}` |
| GET / PATCH / DELETE | `/api/categories/:id` | PATCH `{"name"?, "color"?}`; posts using a deleted category become uncategorised |
| GET | `/api/platforms` | The fixed platform list |

Platforms: `linkedin x instagram threads youtube tiktok reddit bluesky facebook medium substack hackernews newsletter blog other`. Statuses: `draft scheduled posted`.

```sh
curl -s -X POST localhost:4747/api/posts -H 'Content-Type: application/json' \
  -d '{"project_id":1,"title":"Launch post","description":"Hook\n\nBody","date":"2026-12-15","platform":"linkedin"}'
curl -s 'localhost:4747/api/posts?project_id=1&month=2026-12&status=draft'
```

## MCP (Claude Code, Codex, Cursor)

Streamable-HTTP MCP endpoint at `/mcp` (JSON-RPC 2.0, plain JSON responses, no SSE). Tools: `list_projects`, `create_project`, `list_posts`, `create_post`, `update_post`, `delete_post`, `list_categories`, `set_category` (create, update, or delete with `delete: true`).

```sh
claude mcp add --transport http content-calendar http://127.0.0.1:4747/mcp
```

For Codex or Cursor, point an HTTP MCP server entry at the same URL. The server must be running.

## Develop

```sh
cargo test
```

Frontend is plain HTML/CSS/JS in `static/`, embedded into the binary at compile time. Brand logos come from [Simple Icons](https://simpleicons.org) (CC0); LinkedIn's mark is taken from Simple Icons 9.21, the last release that shipped it.
