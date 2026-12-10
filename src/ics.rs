use crate::db::{Error, Post};

pub const DEFAULT_ALARMS: &[u32] = &[60, 0];
const EVENT_MINUTES: u32 = 15;
/// Untimed posts are all-day events; their reminders count back from this time of day.
const ALL_DAY_REMINDER_HOUR: u32 = 9;

/// Comma-separated minutes before the post, e.g. "60,0". Empty means no reminders.
pub fn parse_alarms(s: Option<&str>) -> Result<Vec<u32>, Error> {
    let Some(s) = s else { return Ok(DEFAULT_ALARMS.to_vec()) };
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            p.parse::<u32>()
                .ok()
                .filter(|m| *m <= 7 * 24 * 60)
                .ok_or_else(|| Error::BadRequest(format!("alarms: \"{p}\" is not a number of minutes (0 to 10080)")))
        })
        .collect()
}

pub fn platform_name(key: &str) -> &str {
    match key {
        "linkedin" => "LinkedIn",
        "x" => "X",
        "instagram" => "Instagram",
        "threads" => "Threads",
        "youtube" => "YouTube",
        "tiktok" => "TikTok",
        "reddit" => "Reddit",
        "bluesky" => "Bluesky",
        "facebook" => "Facebook",
        "medium" => "Medium",
        "substack" => "Substack",
        "hackernews" => "Hacker News",
        "newsletter" => "newsletter",
        "blog" => "blog",
        _ => "other",
    }
}

pub fn summary(post: &Post) -> String {
    let names: Vec<&str> = post.platforms.iter().map(|p| platform_name(p)).collect();
    format!("Post on {}: {}", names.join(", "), post.title)
}

/// An iCalendar file with one event per post. Times are floating (no time zone), so each event lands at the
/// post's wall-clock time in whatever zone the calendar app is set to, matching how the UI shows them.
pub fn calendar(posts: &[Post], alarms: &[u32]) -> String {
    let mut out = String::new();
    line(&mut out, "BEGIN:VCALENDAR");
    line(&mut out, "VERSION:2.0");
    line(&mut out, &format!("PRODID:-//content-calendar//{}//EN", env!("CARGO_PKG_VERSION")));
    line(&mut out, "CALSCALE:GREGORIAN");
    line(&mut out, "X-WR-CALNAME:Content calendar");
    for p in posts {
        event(&mut out, p, alarms);
    }
    line(&mut out, "END:VCALENDAR");
    out
}

fn event(out: &mut String, p: &Post, alarms: &[u32]) {
    let day = p.date.replace('-', "");
    let stamp = utc_stamp(&p.updated_at);
    let summary = summary(p);
    line(out, "BEGIN:VEVENT");
    line(out, &format!("UID:post-{}@content-calendar", p.id));
    line(out, &format!("DTSTAMP:{stamp}"));
    line(out, &format!("LAST-MODIFIED:{stamp}"));
    let lead = match &p.time {
        Some(t) => {
            line(out, &format!("DTSTART:{day}T{}00", t.replace(':', "")));
            line(out, &format!("DURATION:PT{EVENT_MINUTES}M"));
            0
        }
        None => {
            line(out, &format!("DTSTART;VALUE=DATE:{day}"));
            line(out, "DURATION:P1D");
            ALL_DAY_REMINDER_HOUR * 60
        }
    };
    line(out, &format!("SUMMARY:{}", escape(&summary)));
    line(out, &format!("DESCRIPTION:{}", escape(&p.description)));
    line(out, &format!("CATEGORIES:{}", escape(&p.status)));
    for &before in alarms {
        let offset = lead as i64 - before as i64;
        line(out, "BEGIN:VALARM");
        line(out, "ACTION:DISPLAY");
        line(out, &format!("DESCRIPTION:{}", escape(&summary)));
        line(out, &format!("TRIGGER:{}", duration(offset)));
        line(out, "END:VALARM");
    }
    line(out, "END:VEVENT");
}

fn duration(minutes: i64) -> String {
    let sign = if minutes < 0 { "-" } else { "" };
    format!("{sign}PT{}M", minutes.abs())
}

/// "2026-12-10T17:42:23Z" -> "20261210T174223Z"
fn utc_stamp(ts: &str) -> String {
    let s: String = ts.chars().filter(|c| c.is_ascii_digit() || *c == 'T').collect();
    format!("{s}Z")
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// Writes one content line, folded at 75 octets without splitting a UTF-8 character (RFC 5545 3.1).
fn line(out: &mut String, s: &str) {
    let mut width = 0;
    for c in s.chars() {
        let n = c.len_utf8();
        if width + n > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}
