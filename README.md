# content-calendar

A tiny local content calendar for planning LinkedIn and other social posts across projects. One Rust binary serves a month-view web UI, a JSON REST API and an MCP endpoint for agents, all backed by a local SQLite file.

Posts can go out on several platforms at once, and the parts of a post can be tagged with the writing framework they use. The editor's Preview shows those tags as coloured boxes on a feed-style card, with a legend and a marker where the feed's "…see more" cut falls. Writing guides (style rules, frameworks, a story library) live in a folder outside the repo and are served to agents over MCP.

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
| `CALENDAR_GUIDES_DIR` | `~/.content-calendar/guides` | Writing guides folder, see [Guides](#guides-and-frameworks) |

There is **no authentication**: the server binds to 127.0.0.1 only and rejects requests whose `Host`/`Origin` is not localhost (blocks other websites and DNS rebinding). Don't expose it on a network.

## Data

The database is `data/calendar.db`. It stays on your machine: `data/*.db` is gitignored and never committed. Back it up by copying the file; SQLite runs in rollback-journal mode (not WAL), so the single file is always complete.

The schema is created on first start and upgraded in place on later starts (for example, databases from before multi-platform posts have their single `platform` column moved into the `post_platform` table). A fresh database gets one project called "Example"; delete it from the "…" menu next to the project switcher (or `DELETE /api/projects/1`).

## Guides and frameworks

Guides are Markdown files in `CALENDAR_GUIDES_DIR` (default `~/.content-calendar/guides`). They are read on every request, so edits show up without a restart, and symlinks are followed, so the folder can point at files you keep elsewhere. Nothing in that folder is part of this repo.

| File | Used for |
|---|---|
| `*.md` | Listed by `list_guides`, returned by `get_guide`, and exposed as MCP resources (`guide:///NAME.md`) |
| `FRAMEWORKS.md` | Also parsed into structured frameworks: names, parts and colours for annotations |
| `banned_words.txt` | Optional. One word or phrase per line (`#` comments allowed); `check_post` flags whole-word, case-insensitive matches |

`FRAMEWORKS.md` format: each framework is a level-2 heading, `## N. Name` (an optional trailing `(tag)` is kept as a tag), followed by any prose and one `Parts:` line of `Label (colour)` pairs:

```md
## 2. Problem, Agitate, Solve
Name a problem the reader recognises, show why it matters now, then give the fix.
Parts: Problem (purple), Agitate (red), Solve (green).
```

Colours are `purple red yellow green blue orange pink teal grey` or `#rrggbb`. A framework whose `Parts:` line has no `Label (colour)` pairs is free-form: any part label is accepted and colours cycle. Markdown was chosen over a JSON file so one human-readable document can be both the guide an agent reads and the definitions the server parses.

To start, copy the neutral sample in [`examples/guides/`](examples/guides):

```sh
mkdir -p ~/.content-calendar && cp -r examples/guides ~/.content-calendar/guides
```

`check_post` targets at least 3 frameworks per post unless `min_frameworks` is passed. Its word list is a crude filter for obvious cases; it cannot judge tone, so treat it as a backstop for a real read-through.

## Annotations

An annotation tags a span of a post's description with a framework part and colour. Offsets are counted in Unicode code points (what JavaScript's `Array.from(text)` counts), not bytes or UTF-16 units.

Agents never compute offsets. They send the exact text (`quote`) and the server finds it; if the quote appears more than once the server asks for `occurrence` (1-based). If an exact match fails, it retries ignoring case, runs of whitespace and curly-versus-straight quotes and dashes. A batch is all-or-nothing, and the error names each failing item.

When a post's description changes, every annotation is moved to the match of its quote nearest its old position. Annotations whose quote no longer appears are deleted and returned in the update response as `dropped_annotations`.

In the UI, open a post and switch Description to **Preview**. Select text to tag it, or click a box to remove it. Editing stays a plain textarea.

`check_post` also reports where the feed's fold falls (about 210 characters or 3 lines, whichever comes first) and paragraphs longer than 4 lines on a phone (estimated at 50 characters per line). Both are estimates, not exact feed rendering.

## REST API

JSON in, JSON out. Errors return `{"error": "..."}` with status 400 or 404. Creates return 201.

| Method | Path | Notes |
|---|---|---|
| GET | `/api/projects` | |
| POST | `/api/projects` | `{"name"}` |
| GET / PATCH / DELETE | `/api/projects/:id` | PATCH `{"name"}`; DELETE removes its posts and categories |
| GET | `/api/posts` | Filters: `project_id`, `month=YYYY-MM`, `from`/`to=YYYY-MM-DD` (inclusive), `platform=linkedin,x` (a post matches if any of its platforms is listed), `status=draft,scheduled`, `category_id` |
| POST | `/api/posts` | Required: `project_id, title, description, date, platforms` (array, at least one). Optional: `time` (HH:MM), `status` (default `draft`), `category_id`. A single `platform` string is still accepted |
| GET / PATCH / DELETE | `/api/posts/:id` | PATCH changes only the fields sent; `null` clears `time` / `category_id`; `platforms` (or legacy `platform`) replaces the set. PATCH responses add `dropped_annotations` |
| GET | `/api/posts/:id/annotations` | The post's annotations, by position |
| POST | `/api/posts/:id/annotations` | `{"framework", "part", "quote", "occurrence"?, "color"?}` or `{"annotations": [...]}`. Returns `created` and the full list |
| GET / DELETE | `/api/annotations/:id` | |
| GET | `/api/posts/:id/check` | `?min_frameworks=3`. Frameworks used, fold, long paragraphs, listed words, `passes` |
| GET | `/api/frameworks` | Parsed `FRAMEWORKS.md`, the default `min_frameworks` and the colour palette |
| GET | `/api/guides` | Guides folder path and its `.md` files |
| GET | `/api/guides/:name` | One guide's Markdown (`name` with or without `.md`) |
| GET | `/api/categories` | `?project_id=` |
| POST | `/api/categories` | `{"project_id", "name", "color": "#4f8cff"}` |
| GET / PATCH / DELETE | `/api/categories/:id` | PATCH `{"name"?, "color"?}`; posts using a deleted category become uncategorised |
| GET | `/api/platforms` | The fixed platform list |

Platforms: `linkedin x instagram threads youtube tiktok reddit bluesky facebook medium substack hackernews newsletter blog other`. Statuses: `draft scheduled posted`.

```sh
curl -s -X POST localhost:4747/api/posts -H 'Content-Type: application/json' \
  -d '{"project_id":1,"title":"Launch post","description":"Hook\n\nBody","date":"2026-12-15","platforms":["linkedin","x"]}'
curl -s 'localhost:4747/api/posts?project_id=1&month=2026-12&status=draft'
curl -s -X POST localhost:4747/api/posts/1/annotations -H 'Content-Type: application/json' \
  -d '{"framework":"aida","part":"Attention","quote":"Hook"}'
curl -s localhost:4747/api/posts/1/check
```

## MCP (Claude Code, Codex, Cursor)

Streamable-HTTP MCP endpoint at `/mcp` (JSON-RPC 2.0, plain JSON responses, no SSE).

| Tool | |
|---|---|
| `list_projects`, `create_project` | |
| `list_posts`, `create_post`, `update_post`, `delete_post` | Posts take `platforms: [...]`; `update_post` reports `dropped_annotations` |
| `list_categories`, `set_category` | `set_category` creates, updates, or deletes with `delete: true` |
| `list_guides`, `get_guide` | The guides folder's Markdown files |
| `list_frameworks` | Structured frameworks with parts and colours |
| `annotate_post`, `list_annotations`, `remove_annotation` | Tag parts of a post by quoting them |
| `check_post` | Frameworks used versus `min_frameworks`, fold, long paragraphs, listed words |

Guides are also MCP resources (`resources/list`, `resources/read`, URIs like `guide:///STYLE.md`).

```sh
claude mcp add --transport http content-calendar http://127.0.0.1:4747/mcp
```

For Codex or Cursor, point an HTTP MCP server entry at the same URL. The server must be running.

A typical drafting session:

1. `list_guides`, then `get_guide` for your style rules, and `list_frameworks`.
2. `list_projects` for a `project_id`, then `create_post` with `platforms`, `status: "draft"` and a date.
3. `annotate_post` with one `{framework, part, quote}` per tagged part.
4. `check_post`; revise with `update_post`, re-tag anything listed in `dropped_annotations`, and check again.

To give an agent a standing workflow (which guides to read, how strict to be), write it as a skill or system prompt on your side and have it call these tools; keep personal rules in the guides folder, not in this repo.

## Develop

```sh
cargo test
```

Tests never read your real guides folder; they build temporary ones (and check that `examples/guides` parses).

Frontend is plain HTML/CSS/JS in `static/`, embedded into the binary at compile time. Brand logos come from [Simple Icons](https://simpleicons.org) (CC0); LinkedIn's mark is taken from Simple Icons 9.21, the last release that shipped it.
