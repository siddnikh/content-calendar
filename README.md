# content-calendar

A local content calendar for planning social posts across projects and platforms, with an MCP server so AI agents can draft, tag and check them.

![License: MIT](https://img.shields.io/badge/license-MIT-blue)
![Rust 1.87+](https://img.shields.io/badge/Rust-1.87%2B-b7410e?logo=rust&logoColor=white)
![MCP](https://img.shields.io/badge/MCP-streamable_HTTP-6e56cf)

![Month view with posts across LinkedIn, X, Bluesky, Threads, YouTube and Substack](docs/screenshots/calendar.png)

## Quick start

Requires [Rust](https://rustup.rs) 1.87 or newer.

```sh
git clone https://github.com/siddnikh/content-calendar
cd content-calendar
cargo run --release
```

Open **http://127.0.0.1:4747**, then connect your agent (Claude Code shown; Codex and Cursor [below](#connect-an-agent)):

```sh
claude mcp add --transport http content-calendar http://127.0.0.1:4747/mcp
```

## What it does

- **One calendar for every project.** A month view with a project switcher and a platform filter. One post can target several platforms, each shown with its logo.
- **Plan in stages.** Posts move through draft, scheduled and posted, with optional colour-coded categories per project.
- **Agents do the busywork.** 16 MCP tools and a REST API let Claude Code, Codex or Cursor create, update and list posts, read your writing guides and tag a post's parts.
- **Structure you can see.** Tag spans of a post with the parts of a writing framework (for example Problem, Agitate, Solve) and preview them on a feed-style card. Agents tag by quoting the text; the server finds the offsets.
- **Mechanical checks before you post.** `check_post` reports which frameworks a post uses, where the feed's "see more" fold falls, paragraphs that run past 4 lines on a phone, and words from your own banned list.
- **Reminders in your own calendar.** Agents export posts as calendar events with reminders for Google, Apple or Outlook, or you subscribe to `/calendar.ics`.
- **One binary, one file.** The web UI is compiled into the binary and SQLite is bundled, so there is nothing else to install or run. All data is in one SQLite file you can back up by copying it.

It plans and reminds; it does not publish to any platform for you.

<p align="center"><img src="docs/screenshots/new-post.png" alt="Post editor with platforms, status, category and project" width="440"></p>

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

## Writing guides

Put your style rules and frameworks as Markdown in `~/.content-calendar/guides`. Agents read them with `list_guides` and `get_guide`; `FRAMEWORKS.md` is also parsed into the frameworks used for tagging, and `banned_words.txt` feeds `check_post`. Edits apply without a restart. Start from the neutral sample:

```sh
mkdir -p ~/.content-calendar && cp -rn examples/guides ~/.content-calendar/guides
```

## How it works

A single-threaded Rust server ([tiny_http](https://crates.io/crates/tiny_http)) serves the web UI from `static/` (embedded at compile time), a JSON REST API under `/api`, an iCalendar feed at `/calendar.ics`, and an MCP endpoint at `/mcp` (streamable HTTP, JSON-RPC 2.0, plain JSON responses). Everything is stored in SQLite through [rusqlite](https://crates.io/crates/rusqlite).

## Configuration

| Variable | Default |
|---|---|
| `CALENDAR_PORT` | `4747` |
| `CALENDAR_DB` | `data/calendar.db` in the clone |
| `CALENDAR_GUIDES_DIR` | `~/.content-calendar/guides` |

## Privacy and data

- Your posts stay on your machine in `data/calendar.db`, which is gitignored. No account, no API keys, no telemetry.
- The web page loads no external scripts, fonts or images.
- The server only listens on 127.0.0.1 and rejects requests whose `Host` or `Origin` is not localhost, which blocks other websites and DNS rebinding. It has no login, so keep it off public networks.
- Your agent sees post text when it calls the MCP tools; what happens to it then depends on the agent you use.

## Docs

[docs/AGENTS.md](docs/AGENTS.md) covers agent setup, the drafting workflow, every MCP tool, the REST API, writing guides, annotations and calendar reminders.

## Status

Early (version 0.1.0) and working: the database, REST API, MCP tools, annotations and calendar export are covered by `cargo test`. There are no prebuilt binaries or tagged releases yet, so you build from source.

## Contributing

```sh
cargo test
```

Tests build temporary guide folders and never touch your real data. The frontend is plain HTML, CSS and JS in `static/`. Issues and pull requests are welcome, including docs, platform logos and testing on other systems.

## License

[MIT](LICENSE). Brand logos come from [Simple Icons](https://simpleicons.org) (CC0).

If content-calendar is useful to you, a star helps other people find it.
