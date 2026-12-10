//! Writing guides live in a directory outside the repo and are read on every request, so edits show up
//! without a restart. `*.md` files are guides; `FRAMEWORKS.md` also defines the annotation frameworks;
//! `banned_words.txt` feeds the word check in `check_post`.

use crate::db::Error;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const FRAMEWORKS_FILE: &str = "FRAMEWORKS.md";
pub const BANNED_WORDS_FILE: &str = "banned_words.txt";

/// Named colours usable in a `Parts:` line. Mid-tones that read on both light and dark backgrounds.
pub const PALETTE: &[(&str, &str)] = &[
    ("purple", "#8b5cf6"),
    ("red", "#ef4444"),
    ("yellow", "#eab308"),
    ("green", "#22c55e"),
    ("blue", "#3b82f6"),
    ("orange", "#f97316"),
    ("pink", "#ec4899"),
    ("teal", "#14b8a6"),
    ("grey", "#8e8e93"),
    ("gray", "#8e8e93"),
];

pub struct Guides {
    pub dir: PathBuf,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Part {
    pub label: String,
    pub color: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Framework {
    pub key: String,
    pub number: Option<u32>,
    pub name: String,
    /// Trailing parenthetical of the heading, e.g. "hook" in "## 1. Opening Line (hook)".
    pub tag: Option<String>,
    pub description: String,
    /// Empty means free-form: any part label is accepted and colours cycle through the palette.
    pub parts: Vec<Part>,
}

#[derive(Serialize)]
pub struct GuideInfo {
    pub name: String,
    pub file: String,
    pub title: Option<String>,
    pub bytes: u64,
}

impl Guides {
    pub fn from_env() -> Self {
        let dir = match std::env::var("CALENDAR_GUIDES_DIR") {
            Ok(v) if !v.trim().is_empty() => expand_home(v.trim()),
            _ => expand_home("~/.content-calendar/guides"),
        };
        Guides { dir }
    }

    pub fn list(&self) -> Vec<GuideInfo> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<GuideInfo> = entries
            .flatten()
            .filter_map(|e| {
                let file = e.file_name().into_string().ok()?;
                let name = file.strip_suffix(".md")?.to_string();
                // metadata() follows symlinks, so a dangling link is skipped rather than listed.
                let meta = std::fs::metadata(e.path()).ok().filter(|m| m.is_file())?;
                let title = std::fs::read_to_string(e.path()).ok().and_then(|t| {
                    t.lines().find_map(|l| l.strip_prefix("# ").map(|h| h.trim().to_string()))
                });
                Some(GuideInfo { name, file, title, bytes: meta.len() })
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }

    /// `name` may be given with or without `.md`, in any case. Only names that `list` returns can be read.
    pub fn get(&self, name: &str) -> Result<(GuideInfo, String), Error> {
        let want = name.trim().trim_end_matches(".md").to_lowercase();
        let info = self.list().into_iter().find(|g| g.name.to_lowercase() == want).ok_or_else(|| {
            let names: Vec<String> = self.list().into_iter().map(|g| g.name).collect();
            Error::NotFound(format!(
                "guide '{name}' not found in {}; available: {}",
                self.dir.display(),
                if names.is_empty() { "(none)".into() } else { names.join(", ") }
            ))
        })?;
        let text = std::fs::read_to_string(self.dir.join(&info.file))
            .map_err(|e| Error::BadRequest(format!("cannot read {}: {e}", info.file)))?;
        Ok((info, text))
    }

    pub fn frameworks(&self) -> Vec<Framework> {
        std::fs::read_to_string(self.dir.join(FRAMEWORKS_FILE)).map(|t| parse_frameworks(&t)).unwrap_or_default()
    }

    /// One word or phrase per line; blank lines and `#` comments are ignored.
    pub fn banned_words(&self) -> Vec<String> {
        let Ok(t) = std::fs::read_to_string(self.dir.join(BANNED_WORDS_FILE)) else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for l in t.lines() {
            let w = l.split('#').next().unwrap_or("").trim().to_lowercase().replace('\u{2019}', "'");
            if !w.is_empty() && !out.contains(&w) {
                out.push(w);
            }
        }
        out
    }
}

fn expand_home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(p),
    }
}

pub fn color_hex(name: &str) -> Option<String> {
    let n = name.trim().to_lowercase();
    if let Some((_, hex)) = PALETTE.iter().find(|(k, _)| *k == n) {
        return Some(hex.to_string());
    }
    let h = n.strip_prefix('#')?;
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{h}"))
}

/// Colour for the n-th distinct part of a framework without defined parts.
pub fn cycle_color(n: usize) -> String {
    PALETTE[n % 4].1.to_string()
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Format: a level-2 heading per framework, `## N. Name` or `## Name`, optionally followed by a
/// parenthetical tag; then prose; then a line `Parts: Label (colour), Label (colour), ...`.
/// Unnumbered headings without a Parts line are treated as ordinary sections and skipped.
pub fn parse_frameworks(text: &str) -> Vec<Framework> {
    let mut out = Vec::new();
    let mut cur: Option<(Option<u32>, String, Option<String>, Vec<String>, Option<Vec<Part>>)> = None;
    let flush = |cur: &mut Option<(Option<u32>, String, Option<String>, Vec<String>, Option<Vec<Part>>)>,
                 out: &mut Vec<Framework>| {
        if let Some((number, name, tag, body, parts)) = cur.take() {
            if number.is_none() && parts.is_none() {
                return;
            }
            out.push(Framework {
                key: slug(&name),
                number,
                name,
                tag,
                description: body.join("\n").trim().to_string(),
                parts: parts.unwrap_or_default(),
            });
        }
    };
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            flush(&mut cur, &mut out);
            let h = h.trim();
            let (number, rest) = match h.split_once(". ") {
                Some((n, r)) if n.trim().parse::<u32>().is_ok() => (n.trim().parse().ok(), r.trim()),
                _ => (None, h),
            };
            let (name, tag) = match rest.strip_suffix(')').and_then(|r| r.rsplit_once(" (")) {
                Some((n, t)) => (n.trim().to_string(), Some(t.trim().to_string())),
                None => (rest.to_string(), None),
            };
            cur = Some((number, name, tag, Vec::new(), None));
        } else if line.starts_with("# ") || line.starts_with("---") {
            flush(&mut cur, &mut out);
        } else if let Some(c) = cur.as_mut() {
            match line.trim().strip_prefix("Parts:") {
                Some(rest) => c.4 = Some(parse_parts(rest)),
                None => c.3.push(line.to_string()),
            }
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Picks every `Label (colour)` pair whose colour is a palette name or hex; anything else in the line
/// (free-form instructions) yields no parts, which makes the framework free-form.
fn parse_parts(s: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|c| open + c) else { break };
        let label = rest[..open].rsplit([',', ';', ':']).next().unwrap_or("").trim().trim_start_matches("and ").trim();
        if let Some(color) = color_hex(&rest[open + 1..close]) {
            if !label.is_empty() && !parts.iter().any(|p| p.label.eq_ignore_ascii_case(label)) {
                parts.push(Part { label: label.to_string(), color });
            }
        }
        rest = &rest[close + 1..];
    }
    parts
}

impl Framework {
    /// Matches a framework by key, name (case-insensitive) or number.
    pub fn find<'a>(list: &'a [Framework], q: &str) -> Option<&'a Framework> {
        let q = q.trim();
        let qs = slug(q);
        list.iter().find(|f| {
            f.key == qs || f.name.eq_ignore_ascii_case(q) || f.number.is_some_and(|n| n.to_string() == q)
        })
    }
}
