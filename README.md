# content-calendar

A local content calendar in a single Rust binary. Plan posts across projects and platforms, and let AI agents draft, tag and check them over MCP.

![Rust](https://img.shields.io/badge/Rust-single_binary-b7410e?logo=rust&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-local-003b57?logo=sqlite&logoColor=white)
![MCP](https://img.shields.io/badge/MCP-ready-6e56cf)
![License](https://img.shields.io/badge/license-MIT-blue)

![Month view](docs/screenshots/calendar.png)

## Features

- Month view with a project switcher and a platform filter
- One post, many platforms, each shown with its real logo
- Draft, scheduled and posted states, and colour-coded categories
- Tag parts of a post with writing frameworks and preview them on a feed-style card
- An MCP server and REST API, so Claude Code, Codex and Cursor can manage the calendar
- Reminders in your own calendar: agents add each post to Google, Apple or Outlook, or subscribe to `/calendar.ics`
- Everything stays on your machine in one SQLite file

<p align="center"><img src="docs/screenshots/new-post.png" alt="Post editor" width="440"></p>

## Quick start

Requires [Rust](https://rustup.rs).

```sh
git clone https://github.com/siddnikh/content-calendar
cd content-calendar
cargo run --release
```

Open **http://127.0.0.1:4747**.

## Connect an agent

Keep the server running, then:

```sh
# Claude Code
claude mcp add --transport http content-calendar http://127.0.0.1:4747/mcp

# Codex
codex mcp add content-calendar --url http://127.0.0.1:4747/mcp
```

For Cursor, add this under `mcpServers` in `~/.cursor/mcp.json`:

```json
"content-calendar": { "url": "http://127.0.0.1:4747/mcp" }
```

Or let your agent set everything up:

```text
Set up content-calendar by following https://github.com/siddnikh/content-calendar/blob/master/docs/AGENTS.md
```

## Configuration

| Variable | Default |
|---|---|
| `CALENDAR_PORT` | `4747` |
| `CALENDAR_DB` | `data/calendar.db` |
| `CALENDAR_GUIDES_DIR` | `~/.content-calendar/guides` |

The server only listens on 127.0.0.1 and has no login. Keep it off public networks.

## Docs

[docs/AGENTS.md](docs/AGENTS.md) covers agent setup, MCP tools, the REST API, writing guides and annotations.

## License

MIT
