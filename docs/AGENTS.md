# content-calendar for agents

Everything an AI agent needs to install, connect to and use content-calendar. Humans only need the [README](../README.md).

## Setup

Follow these steps in order, and stop to ask the user if any step fails.

1. **Check prerequisites.** Run `cargo --version`. If Rust is missing, ask the user before installing it from https://rustup.rs.
2. **Get the code.** If you are not already inside a clone, run:
   ```sh
   git clone https://github.com/siddnikh/content-calendar ~/content-calendar
   cd ~/content-calendar
   ```
3. **Build and start the server** in the background, then wait until it responds:
   ```sh
   cargo build --release
   nohup ./target/release/content-calendar > /tmp/content-calendar.log 2>&1 &
   curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4747/   # expect 200
   ```
   If port 4747 is taken, set `CALENDAR_PORT` and use that port everywhere below.
4. **Register the MCP server** with the agent you are running in:
   - Claude Code: `claude mcp add --transport http content-calendar http://127.0.0.1:4747/mcp`
   - Codex: `codex mcp add content-calendar --url http://127.0.0.1:4747/mcp`
   - Cursor: add `"content-calendar": { "url": "http://127.0.0.1:4747/mcp" }` under `mcpServers` in `~/.cursor/mcp.json`
5. **Create a guides folder** (optional, for writing rules and frameworks):
   ```sh
   mkdir -p ~/.content-calendar && cp -rn examples/guides ~/.content-calendar/guides
   ```
   Ask the user whether they have their own style guide or frameworks file to link in instead.
6. **Verify.** This should list the tools:
   ```sh
   curl -s -X POST http://127.0.0.1:4747/mcp -H 'Content-Type: application/json' \
     -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
   ```
7. **Tell the user** the calendar is at http://127.0.0.1:4747, and that the server stops when the machine restarts. Restart it with step 3. The MCP tools appear in a new agent session.

The database is created at `data/calendar.db` on first start, with one project called "Example". It never leaves the machine and is gitignored.

## Drafting workflow

1. `list_guides`, then `get_guide` for the user's style rules, and `list_frameworks`.
2. `list_projects` for a `project_id`, then `create_post` with `platforms`, `status: "draft"` and a date.
3. `annotate_post` with one `{framework, part, quote}` per tagged part.
4. `check_post`. Revise with `update_post`, re-tag anything listed in `dropped_annotations`, and check again.
5. Add a reminder to the user's own calendar for every post you schedule. See [Reminders](#reminders-in-the-users-calendar).

Example calls:

```json
{"name": "create_post", "arguments": {"project_id": 1, "title": "Launch", "description": "Hook line.\n\nBody.", "date": "2026-12-15", "platforms": ["linkedin", "x"], "status": "draft"}}
{"name": "annotate_post", "arguments": {"post_id": 12, "annotations": [{"framework": "aida", "part": "Attention", "quote": "Hook line."}]}}
{"name": "check_post", "arguments": {"post_id": 12}}
```

Keep personal rules and frameworks in the guides folder, never in this repo.

## Reminders in the user's calendar

**Rule:** whenever you create, date or reschedule a post, also put it in the user's preferred calendar, so they get reminded to publish it.

1. **Know the preferred calendar.** Read `get_guide("PREFERENCES")` if it exists. If it doesn't, ask the user once: which calendar app and which calendar (for example Google, Apple Calendar, Outlook), and how long before each post they want reminders. Then save the answer as `PREFERENCES.md` in the guides folder, e.g.:
   ```md
   # Preferences
   Reminders calendar: Google, "me@example.com", via Apple Calendar on this Mac
   Reminders: 60 and 0 minutes before
   ```
2. **Get the events** with `export_calendar` (pass `post_ids`, or a `project_id` with `from`/`to`). Each event has a `summary`, local `date` and `time`, the post text as `description`, the reminder offsets, and a stable `uid`.
3. **Add them** with the best tool you have, in this order:
   - a calendar MCP server for that provider (Google Calendar, Outlook), creating one event per post with its reminders;
   - on macOS, Calendar.app through `osascript` (it syncs to whatever account the chosen calendar belongs to):
     ```applescript
     tell application "Calendar"
       set e to make new event at end of events of calendar "NAME" with properties {summary:"…", start date:d, end date:(d + 15 * minutes), description:"…"}
       tell e to make new display alarm at end of display alarms with properties {trigger interval:-60}
     end tell
     ```
   - otherwise, save the `ics` text to a file and give it to the user to import, or open it (`open posts.ics` on macOS).
4. **Avoid duplicates.** Before adding, look for an existing event with the same `summary` or the post's `uid` and update it instead. When a post's text, date or time changes, or it's deleted, update or remove its event too.
5. **Tell the user** which calendar the events went into and when the reminders fire.

For a read-only view in any calendar app, subscribe to `http://127.0.0.1:4747/calendar.ics`. It only works on the machine running the server, so phones won't see it; use the steps above for reminders that reach a phone.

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

The neutral sample in `examples/guides/` is a good starting point.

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
| GET | `/calendar.ics` | All matching posts as an iCalendar file with reminders. Same filters as `/api/posts`, plus `alarms=60,0` (minutes before; empty for none) |
| GET | `/api/posts/:id/ics` | One post as an iCalendar file; takes `alarms` |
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

## MCP tools

Streamable-HTTP endpoint at `/mcp` (JSON-RPC 2.0, plain JSON responses, no SSE).

| Tool | Notes |
|---|---|
| `list_projects`, `create_project` | |
| `list_posts`, `create_post`, `update_post`, `delete_post` | Posts take `platforms: [...]`; `update_post` reports `dropped_annotations` |
| `list_categories`, `set_category` | `set_category` creates, updates, or deletes with `delete: true` |
| `list_guides`, `get_guide` | The guides folder's Markdown files |
| `list_frameworks` | Structured frameworks with parts and colours |
| `annotate_post`, `list_annotations`, `remove_annotation` | Tag parts of a post by quoting them |
| `check_post` | Frameworks used versus `min_frameworks`, fold, long paragraphs, listed words |
| `export_calendar` | Posts as calendar events (and an `.ics` file) with reminders, for the user's own calendar |

Guides are also MCP resources (`resources/list`, `resources/read`, URIs like `guide:///STYLE.md`).

## Data and security

SQLite runs in rollback-journal mode (not WAL), so `data/calendar.db` is always a complete file and can be backed up by copying it. The schema is created on first start and upgraded in place on later starts.

There is no authentication. The server binds to 127.0.0.1 and rejects requests whose `Host` or `Origin` is not localhost, which blocks other websites and DNS rebinding.

## Development

```sh
cargo test
```

Tests never read the real guides folder; they build temporary ones. The frontend is plain HTML, CSS and JS in `static/`, embedded at compile time. Brand logos come from [Simple Icons](https://simpleicons.org) (CC0); the LinkedIn mark is from Simple Icons 9.21, the last release that shipped it.
