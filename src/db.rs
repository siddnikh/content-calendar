use crate::guides::{cycle_color, slug, Framework};
use crate::text;
use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const PLATFORMS: &[&str] = &[
    "linkedin", "x", "instagram", "threads", "youtube", "tiktok", "reddit", "bluesky",
    "facebook", "medium", "substack", "hackernews", "newsletter", "blog", "other",
];
pub const STATUSES: &[&str] = &["draft", "scheduled", "posted"];

// AUTOINCREMENT so a deleted id is never handed out again; agents may hold on to old ids.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS project (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE TABLE IF NOT EXISTS category (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    color TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS post (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    date TEXT NOT NULL,
    time TEXT,
    status TEXT NOT NULL DEFAULT 'draft',
    category_id INTEGER REFERENCES category(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE INDEX IF NOT EXISTS post_project_date ON post(project_id, date);
CREATE TABLE IF NOT EXISTS post_platform (
    post_id INTEGER NOT NULL REFERENCES post(id) ON DELETE CASCADE,
    platform TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (post_id, platform)
);
CREATE INDEX IF NOT EXISTS post_platform_platform ON post_platform(platform);
CREATE TABLE IF NOT EXISTS annotation (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    post_id INTEGER NOT NULL REFERENCES post(id) ON DELETE CASCADE,
    start_char INTEGER NOT NULL,
    end_char INTEGER NOT NULL,
    quote TEXT NOT NULL,
    occurrence INTEGER NOT NULL,
    framework TEXT NOT NULL,
    part TEXT NOT NULL,
    color TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
CREATE INDEX IF NOT EXISTS annotation_post ON annotation(post_id, start_char);
";

#[derive(Debug)]
pub enum Error {
    BadRequest(String),
    NotFound(String),
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::BadRequest(m) | Error::NotFound(m) => f.write_str(m),
            Error::Db(e) => write!(f, "database error: {e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn bad(msg: impl Into<String>) -> Error {
    Error::BadRequest(msg.into())
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Category {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Post {
    pub id: i64,
    pub project_id: i64,
    pub title: String,
    pub description: String,
    pub date: String,
    pub time: Option<String>,
    pub platforms: Vec<String>,
    pub status: String,
    pub category_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

/// A coloured box around `quote`, which sits at char offsets [start, end) of the post description.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Annotation {
    pub id: i64,
    pub post_id: i64,
    pub start: usize,
    pub end: usize,
    pub quote: String,
    /// Which match of `quote` (1-based) the box is on, when the quote appears more than once.
    pub occurrence: usize,
    pub framework: String,
    pub part: String,
    pub color: String,
    pub created_at: String,
}

#[derive(Deserialize, Clone)]
pub struct AnnotationSpec {
    pub framework: String,
    pub part: String,
    pub quote: String,
    #[serde(default)]
    pub occurrence: Option<usize>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Deserialize)]
struct PostFields {
    project_id: i64,
    title: String,
    description: String,
    date: String,
    #[serde(default)]
    time: Option<String>,
    #[serde(default)]
    platforms: Option<Value>,
    #[serde(default)]
    platform: Option<Value>,
    #[serde(default = "default_status")]
    status: String,
    #[serde(default)]
    category_id: Option<i64>,
}

fn default_status() -> String {
    "draft".into()
}

#[derive(Default, Deserialize)]
pub struct PostFilter {
    pub project_id: Option<i64>,
    /// YYYY-MM
    pub month: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub platform: Option<Vec<String>>,
    pub status: Option<Vec<String>>,
    pub category_id: Option<i64>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &str) -> Result<Self> {
        if let Some(dir) = std::path::Path::new(path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // Rollback journal (not WAL) so every commit lands in calendar.db itself and a plain
        // file copy is always a complete backup; no -wal/-shm sidecars to forget.
        conn.pragma_update(None, "journal_mode", "DELETE")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let fresh: bool = conn
            .query_row("SELECT count(*) = 0 FROM sqlite_master WHERE name = 'project'", [], |r| r.get(0))?;
        conn.execute_batch(SCHEMA)?;
        migrate_single_platform(&conn)?;
        if fresh {
            conn.execute("INSERT INTO project (name) VALUES ('Example')", [])?;
        }
        Ok(Store { conn })
    }

    // ---- projects

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let mut st = self.conn.prepare("SELECT id, name, created_at FROM project ORDER BY id")?;
        let rows = st.query_map([], project_row)?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn get_project(&self, id: i64) -> Result<Project> {
        self.conn
            .query_row("SELECT id, name, created_at FROM project WHERE id = ?1", [id], project_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("project {id} not found")))
    }

    pub fn create_project(&self, name: &str) -> Result<Project> {
        let name = non_empty(name, "name")?;
        self.conn.execute("INSERT INTO project (name) VALUES (?1)", [name])?;
        self.get_project(self.conn.last_insert_rowid())
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<Project> {
        let name = non_empty(name, "name")?;
        self.get_project(id)?;
        self.conn.execute("UPDATE project SET name = ?1 WHERE id = ?2", params![name, id])?;
        self.get_project(id)
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.get_project(id)?;
        self.conn.execute("DELETE FROM project WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- categories

    pub fn list_categories(&self, project_id: Option<i64>) -> Result<Vec<Category>> {
        let mut st = self.conn.prepare(
            "SELECT id, project_id, name, color FROM category
             WHERE ?1 IS NULL OR project_id = ?1 ORDER BY project_id, name COLLATE NOCASE",
        )?;
        let rows = st.query_map([project_id], category_row)?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn get_category(&self, id: i64) -> Result<Category> {
        self.conn
            .query_row("SELECT id, project_id, name, color FROM category WHERE id = ?1", [id], category_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("category {id} not found")))
    }

    pub fn create_category(&self, project_id: i64, name: &str, color: Option<&str>) -> Result<Category> {
        self.get_project(project_id)?;
        let name = non_empty(name, "name")?;
        let color = valid_color(color.unwrap_or("#8e8e93"))?;
        self.conn.execute(
            "INSERT INTO category (project_id, name, color) VALUES (?1, ?2, ?3)",
            params![project_id, name, color],
        )?;
        self.get_category(self.conn.last_insert_rowid())
    }

    pub fn update_category(&self, id: i64, name: Option<&str>, color: Option<&str>) -> Result<Category> {
        let cur = self.get_category(id)?;
        let name = match name {
            Some(n) => non_empty(n, "name")?,
            None => cur.name,
        };
        let color = match color {
            Some(c) => valid_color(c)?,
            None => cur.color,
        };
        self.conn
            .execute("UPDATE category SET name = ?1, color = ?2 WHERE id = ?3", params![name, color, id])?;
        self.get_category(id)
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.get_category(id)?;
        self.conn.execute("DELETE FROM category WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- posts

    pub fn list_posts(&self, f: &PostFilter) -> Result<Vec<Post>> {
        let mut sql = format!("{POST_SELECT} WHERE 1=1");
        let mut args: Vec<SqlValue> = Vec::new();
        let mut push = |clause: &str, v: SqlValue| {
            args.push(v);
            sql.push_str(&clause.replace('?', &format!("?{}", args.len())));
        };
        if let Some(p) = f.project_id {
            push(" AND project_id = ?", p.into());
        }
        if let Some(m) = &f.month {
            if !is_month(m) {
                return Err(bad("month must be YYYY-MM"));
            }
            push(" AND substr(date, 1, 7) = ?", m.clone().into());
        }
        if let Some(d) = &f.from {
            valid_date(d)?;
            push(" AND date >= ?", d.clone().into());
        }
        if let Some(d) = &f.to {
            valid_date(d)?;
            push(" AND date <= ?", d.clone().into());
        }
        if let Some(c) = f.category_id {
            push(" AND category_id = ?", c.into());
        }
        let mut in_list = |col: &str, vals: &[String], allowed: &[&str], wrap: &str| -> Result<()> {
            if vals.is_empty() {
                return Ok(());
            }
            let mut marks = Vec::new();
            for v in vals {
                let v = v.to_lowercase();
                one_of(&v, allowed, col)?;
                args.push(v.into());
                marks.push(format!("?{}", args.len()));
            }
            sql.push_str(&wrap.replace("{}", &marks.join(",")));
            Ok(())
        };
        if let Some(p) = &f.platform {
            in_list("platform", p, PLATFORMS, " AND id IN (SELECT post_id FROM post_platform WHERE platform IN ({}))")?;
        }
        if let Some(s) = &f.status {
            in_list("status", s, STATUSES, " AND status IN ({})")?;
        }
        sql.push_str(" ORDER BY date, time IS NULL, time, id");
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map(params_from_iter(args), post_row)?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn get_post(&self, id: i64) -> Result<Post> {
        self.conn
            .query_row(&format!("{POST_SELECT} WHERE id = ?1"), [id], post_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("post {id} not found")))
    }

    pub fn create_post(&self, input: &Value) -> Result<Post> {
        let p: PostFields = serde_json::from_value(input.clone()).map_err(|e| bad(e.to_string()))?;
        let (p, platforms) = self.validate(p)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO post (project_id, title, description, date, time, status, category_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![p.project_id, p.title, p.description, p.date, p.time, p.status, p.category_id],
        )?;
        let id = tx.last_insert_rowid();
        set_platforms(&tx, id, &platforms)?;
        tx.commit()?;
        self.get_post(id)
    }

    pub fn update_post(&self, id: i64, patch: &Value) -> Result<Post> {
        Ok(self.update_post_reporting(id, patch)?.0)
    }

    /// Partial update: keys absent from `patch` keep their value; `null` clears optional fields.
    /// When the description changes, annotations are re-anchored to their quote; the ones whose quote
    /// is gone are deleted and returned.
    pub fn update_post_reporting(&self, id: i64, patch: &Value) -> Result<(Post, Vec<Annotation>)> {
        let patch = patch.as_object().ok_or_else(|| bad("body must be a JSON object"))?;
        let mut merged: Map<String, Value> = match serde_json::to_value(self.get_post(id)?) {
            Ok(Value::Object(m)) => m,
            _ => unreachable!(),
        };
        // A legacy single `platform` in the patch replaces the whole set, like `platforms` does.
        if patch.contains_key("platforms") || patch.contains_key("platform") {
            merged.remove("platforms");
        }
        for key in ["project_id", "title", "description", "date", "time", "platforms", "platform", "status", "category_id"] {
            if let Some(v) = patch.get(key) {
                merged.insert(key.into(), v.clone());
            }
        }
        let p: PostFields = serde_json::from_value(Value::Object(merged)).map_err(|e| bad(e.to_string()))?;
        let (p, platforms) = self.validate(p)?;
        let old_description = self.get_post(id)?.description;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE post SET project_id = ?1, title = ?2, description = ?3, date = ?4, time = ?5,
             status = ?6, category_id = ?7,
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE id = ?8",
            params![p.project_id, p.title, p.description, p.date, p.time, p.status, p.category_id, id],
        )?;
        set_platforms(&tx, id, &platforms)?;
        let mut dropped = Vec::new();
        if p.description != old_description {
            for a in self.list_annotations(id)? {
                match text::reanchor(&p.description, &a.quote, a.start) {
                    Some((s, e, occ)) => {
                        let quote = text::slice_chars(&p.description, s, e);
                        tx.execute(
                            "UPDATE annotation SET start_char = ?1, end_char = ?2, occurrence = ?3, quote = ?4 WHERE id = ?5",
                            params![s as i64, e as i64, occ as i64, quote, a.id],
                        )?;
                    }
                    None => {
                        tx.execute("DELETE FROM annotation WHERE id = ?1", [a.id])?;
                        dropped.push(a);
                    }
                }
            }
        }
        tx.commit()?;
        Ok((self.get_post(id)?, dropped))
    }

    // ---- annotations

    pub fn list_annotations(&self, post_id: i64) -> Result<Vec<Annotation>> {
        let mut st = self.conn.prepare(
            "SELECT id, post_id, start_char, end_char, quote, occurrence, framework, part, color, created_at
             FROM annotation WHERE post_id = ?1 ORDER BY start_char, end_char DESC, id",
        )?;
        let rows = st.query_map([post_id], annotation_row)?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn get_annotation(&self, id: i64) -> Result<Annotation> {
        self.conn
            .query_row(
                "SELECT id, post_id, start_char, end_char, quote, occurrence, framework, part, color, created_at
                 FROM annotation WHERE id = ?1",
                [id],
                annotation_row,
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("annotation {id} not found")))
    }

    /// All-or-nothing: if any spec fails, nothing is stored and the error names each failing item.
    /// `frameworks` empty means no framework file is configured, so any framework name is accepted.
    /// Re-adding an identical box returns the existing annotation.
    pub fn add_annotations(&self, post_id: i64, specs: &[AnnotationSpec], frameworks: &[Framework]) -> Result<Vec<Annotation>> {
        let post = self.get_post(post_id)?;
        if specs.is_empty() {
            return Err(bad("no annotations given"));
        }
        let existing = self.list_annotations(post_id)?;
        let mut planned: Vec<(usize, usize, usize, String, String, String, String)> = Vec::new();
        let mut errors = Vec::new();
        for (i, sp) in specs.iter().enumerate() {
            let label = if specs.len() > 1 { format!("annotation {}: ", i + 1) } else { String::new() };
            let resolved = (|| -> std::result::Result<_, String> {
                let (fkey, part, defined_color) = resolve_part(frameworks, &sp.framework, &sp.part)?;
                let (s, e, occ) = text::resolve_quote(&post.description, &sp.quote, sp.occurrence)?;
                let color = match &sp.color {
                    Some(c) => crate::guides::color_hex(c).ok_or_else(|| format!("color '{c}' is not a palette name or #rrggbb"))?,
                    None => defined_color.unwrap_or_else(|| {
                        let same = |f: &str, p: &str, c: &str| (f == fkey && p.eq_ignore_ascii_case(&part)).then(|| c.to_string());
                        existing
                            .iter()
                            .find_map(|a| same(&a.framework, &a.part, &a.color))
                            .or_else(|| planned.iter().find_map(|x| same(&x.3, &x.4, &x.5)))
                            .unwrap_or_else(|| {
                                let mut seen: Vec<&str> = existing.iter().filter(|a| a.framework == fkey).map(|a| a.part.as_str()).collect();
                                seen.extend(planned.iter().filter(|x| x.3 == fkey).map(|x| x.4.as_str()));
                                seen.sort_unstable_by_key(|p| p.to_lowercase());
                                seen.dedup_by_key(|p| p.to_lowercase());
                                cycle_color(seen.len())
                            })
                    }),
                };
                let quote = text::slice_chars(&post.description, s, e);
                Ok((s, e, occ, fkey, part, color, quote))
            })();
            match resolved {
                Ok(x) => planned.push(x),
                Err(m) => errors.push(format!("{label}{m}")),
            }
        }
        if !errors.is_empty() {
            return Err(bad(errors.join("; ")));
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut ids = Vec::new();
        for (s, e, occ, fkey, part, color, quote) in planned {
            let dup: Option<i64> = tx
                .query_row(
                    "SELECT id FROM annotation WHERE post_id = ?1 AND start_char = ?2 AND end_char = ?3
                     AND framework = ?4 AND part = ?5",
                    params![post_id, s as i64, e as i64, fkey, part],
                    |r| r.get(0),
                )
                .optional()?;
            ids.push(match dup {
                Some(id) => id,
                None => {
                    tx.execute(
                        "INSERT INTO annotation (post_id, start_char, end_char, quote, occurrence, framework, part, color)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![post_id, s as i64, e as i64, quote, occ as i64, fkey, part, color],
                    )?;
                    tx.last_insert_rowid()
                }
            });
        }
        tx.commit()?;
        ids.into_iter().map(|id| self.get_annotation(id)).collect()
    }

    pub fn delete_annotation(&self, id: i64) -> Result<Annotation> {
        let a = self.get_annotation(id)?;
        self.conn.execute("DELETE FROM annotation WHERE id = ?1", [id])?;
        Ok(a)
    }

    pub fn delete_post(&self, id: i64) -> Result<()> {
        self.get_post(id)?;
        self.conn.execute("DELETE FROM post WHERE id = ?1", [id])?;
        Ok(())
    }

    fn validate(&self, mut p: PostFields) -> Result<(PostFields, Vec<String>)> {
        self.get_project(p.project_id)?;
        p.title = non_empty(&p.title, "title")?;
        if p.description.trim().is_empty() {
            return Err(bad("description is required"));
        }
        valid_date(&p.date)?;
        p.time = match p.time.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(t) if is_time(t) => Some(t.to_string()),
            Some(_) => return Err(bad("time must be HH:MM (24h)")),
        };
        let platforms = platform_set(p.platforms.take().or(p.platform.take()))?;
        one_of(&p.status, STATUSES, "status")?;
        if let Some(cid) = p.category_id {
            if self.get_category(cid)?.project_id != p.project_id {
                return Err(bad("category belongs to a different project"));
            }
        }
        Ok((p, platforms))
    }
}

const POST_SELECT: &str = "SELECT post.*, (SELECT group_concat(platform, ',' ORDER BY position)
    FROM post_platform WHERE post_id = post.id) AS platforms FROM post";

/// Databases from before multi-platform posts kept one `platform` column on `post`; move it into
/// `post_platform` and drop the column. Safe to run on every start.
fn migrate_single_platform(conn: &Connection) -> Result<()> {
    let has_col: bool = conn.query_row(
        "SELECT count(*) > 0 FROM pragma_table_info('post') WHERE name = 'platform'",
        [],
        |r| r.get(0),
    )?;
    if !has_col {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "INSERT OR IGNORE INTO post_platform (post_id, platform, position) SELECT id, lower(platform), 0 FROM post;
         ALTER TABLE post DROP COLUMN platform;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Accepts an array or a comma-separated string; dedupes, keeps order, requires at least one.
fn platform_set(v: Option<Value>) -> Result<Vec<String>> {
    let raw: Vec<String> = match v {
        Some(Value::Array(a)) => a
            .into_iter()
            .map(|x| x.as_str().map(String::from).ok_or_else(|| bad("platforms must be strings")))
            .collect::<Result<_>>()?,
        Some(Value::String(s)) => s.split(',').map(String::from).collect(),
        None | Some(Value::Null) => Vec::new(),
        Some(_) => return Err(bad("platforms must be an array of strings")),
    };
    let mut out: Vec<String> = Vec::new();
    for p in raw {
        let p = p.trim().to_lowercase();
        if p.is_empty() {
            continue;
        }
        one_of(&p, PLATFORMS, "platform")?;
        if !out.contains(&p) {
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err(bad("platforms is required: at least one platform"));
    }
    Ok(out)
}

fn set_platforms(conn: &Connection, post_id: i64, platforms: &[String]) -> Result<()> {
    conn.execute("DELETE FROM post_platform WHERE post_id = ?1", [post_id])?;
    for (i, p) in platforms.iter().enumerate() {
        conn.execute(
            "INSERT INTO post_platform (post_id, platform, position) VALUES (?1, ?2, ?3)",
            params![post_id, p, i as i64],
        )?;
    }
    Ok(())
}

pub fn platforms_json() -> Value {
    json!(PLATFORMS)
}

fn project_row(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project { id: r.get(0)?, name: r.get(1)?, created_at: r.get(2)? })
}

fn category_row(r: &Row) -> rusqlite::Result<Category> {
    Ok(Category { id: r.get(0)?, project_id: r.get(1)?, name: r.get(2)?, color: r.get(3)? })
}

fn post_row(r: &Row) -> rusqlite::Result<Post> {
    Ok(Post {
        id: r.get("id")?,
        project_id: r.get("project_id")?,
        title: r.get("title")?,
        description: r.get("description")?,
        date: r.get("date")?,
        time: r.get("time")?,
        platforms: r
            .get::<_, Option<String>>("platforms")?
            .map(|s| s.split(',').map(String::from).collect())
            .unwrap_or_default(),
        status: r.get("status")?,
        category_id: r.get("category_id")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

/// Returns (framework key, canonical part label, colour from the framework file if it defines one).
fn resolve_part(frameworks: &[Framework], framework: &str, part: &str) -> std::result::Result<(String, String, Option<String>), String> {
    let part = part.trim();
    if part.is_empty() {
        return Err("part is required".into());
    }
    if frameworks.is_empty() {
        let key = slug(framework);
        if key.is_empty() {
            return Err("framework is required".into());
        }
        return Ok((key, part.to_string(), None));
    }
    let f = Framework::find(frameworks, framework).ok_or_else(|| {
        let keys: Vec<&str> = frameworks.iter().map(|f| f.key.as_str()).collect();
        format!("unknown framework '{framework}'; use one of: {}", keys.join(", "))
    })?;
    if f.parts.is_empty() {
        return Ok((f.key.clone(), part.to_string(), None));
    }
    let p = f.parts.iter().find(|p| p.label.eq_ignore_ascii_case(part) || slug(&p.label) == slug(part)).ok_or_else(|| {
        let labels: Vec<&str> = f.parts.iter().map(|p| p.label.as_str()).collect();
        format!("framework '{}' has no part '{part}'; parts are: {}", f.key, labels.join(", "))
    })?;
    Ok((f.key.clone(), p.label.clone(), Some(p.color.clone())))
}

fn annotation_row(r: &Row) -> rusqlite::Result<Annotation> {
    Ok(Annotation {
        id: r.get(0)?,
        post_id: r.get(1)?,
        start: r.get::<_, i64>(2)? as usize,
        end: r.get::<_, i64>(3)? as usize,
        quote: r.get(4)?,
        occurrence: r.get::<_, i64>(5)? as usize,
        framework: r.get(6)?,
        part: r.get(7)?,
        color: r.get(8)?,
        created_at: r.get(9)?,
    })
}

fn non_empty(s: &str, field: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() {
        Err(bad(format!("{field} is required")))
    } else {
        Ok(s.to_string())
    }
}

fn one_of(v: &str, allowed: &[&str], field: &str) -> Result<()> {
    if allowed.contains(&v) {
        Ok(())
    } else {
        Err(bad(format!("{field} must be one of: {}", allowed.join(", "))))
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_month(s: &str) -> bool {
    s.len() == 7
        && s.is_ascii()
        && digits(&s[..4])
        && &s[4..5] == "-"
        && matches!(s[5..].parse::<u32>(), Ok(1..=12))
        && digits(&s[5..])
}

fn valid_date(s: &str) -> Result<()> {
    let ok = s.len() == 10 && s.is_ascii() && is_month(&s[..7]) && &s[7..8] == "-" && digits(&s[8..]) && {
        let (y, m, d): (u32, u32, u32) = (s[..4].parse().unwrap(), s[5..7].parse().unwrap(), s[8..].parse().unwrap());
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize - 1];
        (1..=days).contains(&d)
    };
    if ok {
        Ok(())
    } else {
        Err(bad(format!("invalid date '{s}', expected YYYY-MM-DD")))
    }
}

fn is_time(s: &str) -> bool {
    s.len() == 5
        && s.is_ascii()
        && &s[2..3] == ":"
        && digits(&s[..2])
        && digits(&s[3..])
        && s[..2].parse::<u32>().unwrap() < 24
        && s[3..].parse::<u32>().unwrap() < 60
}

fn valid_color(c: &str) -> Result<String> {
    let c = c.trim();
    let hex = c.strip_prefix('#').unwrap_or(c);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(format!("#{}", hex.to_lowercase()))
    } else {
        Err(bad("color must be a hex colour like #4f8cff"))
    }
}
