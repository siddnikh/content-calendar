//! Text helpers for annotations and post checks. Every offset is a count of Unicode scalar values
//! (Rust `char`s, JS `Array.from(str)` items), never bytes or UTF-16 units.

use serde::Serialize;

/// The feed cut is roughly 210 characters or 3 lines, whichever comes first.
pub const FOLD_CHARS: usize = 210;
pub const FOLD_LINES: usize = 3;
/// Estimated characters per wrapped line on a phone; used for the "no block over N lines" check.
pub const MOBILE_LINE_CHARS: usize = 50;
pub const MAX_BLOCK_LINES: usize = 4;

/// All non-overlapping exact matches, as char offsets.
fn exact_matches(text: &str, quote: &str) -> Vec<(usize, usize)> {
    let qlen = quote.chars().count();
    let mut out = Vec::new();
    let mut chars_before = 0;
    let mut last_byte = 0;
    for (b, _) in text.match_indices(quote) {
        chars_before += text[last_byte..b].chars().count();
        last_byte = b;
        out.push((chars_before, chars_before + qlen));
    }
    out
}

fn normalize_char(c: char, out: &mut Vec<char>) {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => out.push('\''),
        '\u{201C}' | '\u{201D}' | '\u{201F}' | '\u{2033}' => out.push('"'),
        '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
        '\u{2026}' => out.extend(['.', '.', '.']),
        c => out.extend(c.to_lowercase()),
    }
}

/// Lower-cased text with whitespace runs collapsed and typographic quotes, dashes and ellipses made
/// plain, plus for every normalized char the index of the original char it came from.
fn normalize(text: &str) -> (Vec<char>, Vec<usize>) {
    let (mut norm, mut map) = (Vec::new(), Vec::new());
    let mut in_space = false;
    for (i, c) in text.chars().enumerate() {
        if c.is_whitespace() {
            if !in_space {
                norm.push(' ');
                map.push(i);
            }
            in_space = true;
            continue;
        }
        in_space = false;
        let before = norm.len();
        normalize_char(c, &mut norm);
        map.extend(std::iter::repeat_n(i, norm.len() - before));
    }
    (norm, map)
}

fn fuzzy_matches(text: &str, quote: &str) -> Vec<(usize, usize)> {
    let (t, map) = normalize(text);
    let (q, _) = normalize(quote.trim());
    if q.is_empty() || q.len() > t.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= t.len() {
        if t[i..i + q.len()] == q[..] {
            out.push((map[i], map[i + q.len() - 1] + 1));
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Exact matches if any, else matches that ignore case, whitespace runs and quote/dash style.
pub fn find_quote(text: &str, quote: &str) -> Vec<(usize, usize)> {
    let q = quote.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let exact = exact_matches(text, q);
    if exact.is_empty() { fuzzy_matches(text, q) } else { exact }
}

/// `occurrence` is 1-based. Returns (start, end, occurrence).
pub fn resolve_quote(text: &str, quote: &str, occurrence: Option<usize>) -> Result<(usize, usize, usize), String> {
    if quote.trim().is_empty() {
        return Err("quote is empty".into());
    }
    let hits = find_quote(text, quote);
    let shown: String = quote.trim().chars().take(60).collect();
    match (hits.len(), occurrence) {
        (0, _) => Err(format!("quote \"{shown}\" was not found in the post text; copy it exactly from the description")),
        (1, None | Some(1)) => Ok((hits[0].0, hits[0].1, 1)),
        (n, None) => Err(format!("quote \"{shown}\" appears {n} times; pass occurrence (1 to {n}) or quote more text")),
        (n, Some(k)) if k == 0 || k > n => Err(format!("occurrence {k} is out of range; quote \"{shown}\" appears {n} time(s)")),
        (_, Some(k)) => Ok((hits[k - 1].0, hits[k - 1].1, k)),
    }
}

/// After an edit, finds the match of `quote` nearest the annotation's old start.
pub fn reanchor(text: &str, quote: &str, old_start: usize) -> Option<(usize, usize, usize)> {
    let hits = find_quote(text, quote);
    let (i, &(s, e)) = hits.iter().enumerate().min_by_key(|(_, (s, _))| s.abs_diff(old_start))?;
    Some((s, e, i + 1))
}

pub fn slice_chars(text: &str, start: usize, end: usize) -> String {
    text.chars().skip(start).take(end.saturating_sub(start)).collect()
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Fold {
    /// Char offset where the feed cuts the post.
    pub offset: usize,
    /// "chars" or "lines": which limit cut first.
    pub reason: &'static str,
    pub above_fold: String,
}

/// None when the whole post shows without a "see more".
pub fn fold(text: &str) -> Option<Fold> {
    let chars: Vec<char> = text.chars().collect();
    let by_lines = chars.iter().enumerate().filter(|(_, c)| **c == '\n').nth(FOLD_LINES - 1).map(|(i, _)| i);
    let (offset, reason) = match by_lines {
        Some(l) if l < FOLD_CHARS => (l, "lines"),
        _ => (FOLD_CHARS, "chars"),
    };
    if offset >= chars.len() || chars[offset..].iter().all(|c| c.is_whitespace()) {
        return None;
    }
    Some(Fold { offset, reason, above_fold: chars[..offset].iter().collect() })
}

#[derive(Serialize, Debug)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    /// Estimated lines on a phone.
    pub lines: usize,
    pub text: String,
}

/// Paragraphs (runs of non-blank lines) with their estimated wrapped line count on a phone.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut pos = 0;
    let mut cur: Option<(usize, usize, usize)> = None;
    for line in text.split('\n') {
        let n = line.chars().count();
        if line.trim().is_empty() {
            if let Some((s, e, l)) = cur.take() {
                out.push(Block { start: s, end: e, lines: l, text: slice_chars(text, s, e) });
            }
        } else {
            let wrapped = n.div_ceil(MOBILE_LINE_CHARS).max(1);
            cur = Some(match cur {
                Some((s, _, l)) => (s, pos + n, l + wrapped),
                None => (pos, pos + n, wrapped),
            });
        }
        pos += n + 1;
    }
    if let Some((s, e, l)) = cur {
        out.push(Block { start: s, end: e, lines: l, text: slice_chars(text, s, e) });
    }
    out
}

#[derive(Serialize, Debug)]
pub struct WordHit {
    pub word: String,
    pub start: usize,
    pub end: usize,
    pub context: String,
}

/// Whole-word, case-insensitive matches of each listed word or phrase; straight and curly apostrophes
/// are treated alike.
pub fn find_words(text: &str, words: &[String]) -> Vec<WordHit> {
    let orig: Vec<char> = text.chars().collect();
    // One output char per input char so offsets stay aligned.
    let low: Vec<char> = orig
        .iter()
        .map(|&c| if c == '\u{2019}' { '\'' } else { c.to_lowercase().next().unwrap_or(c) })
        .collect();
    let word_char = |c: char| c.is_alphanumeric() || c == '\'';
    let mut hits = Vec::new();
    for w in words {
        let wc: Vec<char> = w.chars().collect();
        if wc.is_empty() || wc.len() > low.len() {
            continue;
        }
        for i in 0..=low.len() - wc.len() {
            let end = i + wc.len();
            let bounded = (i == 0 || !word_char(low[i - 1])) && (end == low.len() || !word_char(low[end]));
            if bounded && low[i..end] == wc[..] {
                let cs = i.saturating_sub(30);
                let ce = (end + 30).min(orig.len());
                hits.push(WordHit {
                    word: w.clone(),
                    start: i,
                    end,
                    context: orig[cs..ce].iter().collect::<String>().replace('\n', " "),
                });
            }
        }
    }
    hits.sort_by_key(|h| h.start);
    hits
}
