//! Antigravity CLI status line. Rust port of `statusline/antigravity/agy-statusline`
//! that produces byte-identical output in a single process: no jq, awk, or
//! subshells. The only child process is `git status`, which is spawned first
//! so it overlaps with assembling the remaining segments.

use serde_json::Value;
use std::env;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const RST: &str = "\x1b[0m";
const YEL: &str = "1;38;2;224;175;104"; // bold #e0af68
const SEP: &str = "\x1b[90m · \x1b[0m";
const SEP_WIDTH: usize = 3;
/// Keep rows at least this many columns narrower than the terminal so TUI
/// horizontal padding does not truncate or soft-wrap a row.
const EDGE_MARGIN: usize = 4;

fn main() {
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let input: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let f = Fields::from_json(&input);

    let home = env::var("HOME").unwrap_or_default();
    let cwd = if f.cwd.is_empty() { logical_pwd() } else { f.cwd.clone() };
    let cwd_is_dir = !cwd.is_empty() && Path::new(&cwd).is_dir();

    // Start git immediately so it runs concurrently with the rest of the work.
    let git = if cwd_is_dir { spawn_git(&cwd) } else { None };

    let mut parts: Vec<String> = Vec::with_capacity(14);
    add(&mut parts, "90", &short_hostname());
    add(&mut parts, "36", &shorten_home(&cwd, &home));

    if cwd_is_dir {
        if let Some(info) = git.and_then(wait_git).as_deref().and_then(parse_porcelain) {
            parts.push(format_git(&info));
        } else if !f.vcs_branch.is_empty() {
            let mut gseg = format!("\x1b[1;38;2;187;154;247m\u{e0a0} {}{RST}", f.vcs_branch);
            if f.vcs_dirty {
                gseg += &format!(" \x1b[{YEL}m[!]{RST}");
            }
            parts.push(gseg);
        }
    }

    if f.sandbox {
        add(&mut parts, "1;38;2;158;206;106", "sandbox"); // bold #9ece6a
    }

    add(&mut parts, "34", &f.model);
    add(&mut parts, "33", &f.cycle_mode);
    if f.confirm {
        add(&mut parts, "33", "Ask for approval");
    }

    if let Some(w) = f.week {
        add(&mut parts, "33", &format!("Wk {w}%"));
    }
    if let Some(h) = f.five {
        add(&mut parts, "33", &format!("5h {h}%"));
    }
    if f.week.is_none() && f.five.is_none() {
        if let Some(q) = f.other_quota {
            add(&mut parts, "33", &format!("quota {q}%"));
        }
    }

    if let Some(r) = f.remain {
        let col = if r < 20 {
            "31"
        } else if r < 50 {
            "33"
        } else {
            "32"
        };
        add(&mut parts, col, &format!("{r}% left"));
    }

    if let Some(c) = &f.cost {
        add(&mut parts, "32", &format!("${c}"));
    }

    let width = wrap_width(f.term_width, env::var("COLUMNS").ok().as_deref());
    let out = layout(&parts, width);
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

#[derive(Debug, Default, PartialEq)]
struct Fields {
    cwd: String,
    vcs_branch: String,
    vcs_dirty: bool,
    sandbox: bool,
    model: String,
    cycle_mode: String,
    confirm: bool,
    week: Option<i64>,
    five: Option<i64>,
    other_quota: Option<i64>,
    remain: Option<i64>,
    cost: Option<String>,
    term_width: Option<usize>,
}

#[derive(Clone, Copy)]
struct QuotaBucket<'a> {
    key: &'a str,
    remaining_fraction: f64,
    reset_in_seconds: Option<f64>,
}

impl Fields {
    fn from_json(v: &Value) -> Self {
        let p = |path: &[&str]| -> &Value {
            path.iter().fold(v, |cur, k| cur.get(k).unwrap_or(&Value::Null))
        };

        let m = match v.get("model") {
            Some(obj @ Value::Object(_)) => obj,
            _ => &Value::Null,
        };
        let mid = alt(&[m.get("id").unwrap_or(&Value::Null), m.get("display_name").unwrap_or(&Value::Null)])
            .to_ascii_lowercase();
        let tier = ["carbon", "neon", "argon", "hydrogen", "flash", "pro"]
            .into_iter()
            .find(|&t| mid.contains(t))
            .unwrap_or("");
        let fam = ["gemini", "claude", "gpt"]
            .into_iter()
            .find(|&f| mid.contains(f))
            .unwrap_or("");

        let mname = alt(&[
            m.get("display_name").unwrap_or(&Value::Null),
            m.get("id").unwrap_or(&Value::Null),
        ]);
        let meff = match m.get("effort") {
            Some(Value::String(s)) => s.to_ascii_lowercase(),
            _ => String::new(),
        };
        let mlow = mname.to_ascii_lowercase();
        let model = if !mname.is_empty()
            && !meff.is_empty()
            && !mlow.ends_with(&format!(" {meff}"))
            && !mlow.contains(&format!("({meff})"))
        {
            format!("{mname} {meff}")
        } else {
            mname
        };

        let all_q: Vec<QuotaBucket<'_>> = match v.get("quota") {
            Some(Value::Object(map)) => map
                .iter()
                .filter_map(|(k, b)| {
                    if b.get("disabled") == Some(&Value::Bool(true)) {
                        return None;
                    }
                    let rf = b.get("remaining_fraction")?.as_f64()?;
                    let reset = b.get("reset_in_seconds").and_then(Value::as_f64);
                    Some(QuotaBucket {
                        key: k.as_str(),
                        remaining_fraction: rf,
                        reset_in_seconds: reset,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };

        let tier_q: Vec<QuotaBucket<'_>> = if !tier.is_empty() {
            all_q
                .iter()
                .copied()
                .filter(|b| b.key.to_ascii_lowercase().contains(tier))
                .collect()
        } else {
            Vec::new()
        };
        let fam_q: Vec<QuotaBucket<'_>> = if !fam.is_empty() {
            all_q
                .iter()
                .copied()
                .filter(|b| b.key.to_ascii_lowercase().contains(fam))
                .collect()
        } else {
            Vec::new()
        };
        let q: &[QuotaBucket<'_>] = if !tier_q.is_empty() {
            &tier_q
        } else if !fam_q.is_empty() {
            &fam_q
        } else {
            &all_q
        };

        let is_weekly_key = |kl: &str| kl.contains("weekly") || kl.contains("7d") || kl.contains("seven");
        let week_f = q
            .iter()
            .filter(|b| {
                let kl = b.key.to_ascii_lowercase();
                is_weekly_key(&kl) || b.reset_in_seconds.unwrap_or(0.0) > 86400.0
            })
            .min_by(|a, b| a.remaining_fraction.total_cmp(&b.remaining_fraction))
            .map(|b| b.remaining_fraction);

        let five_f = q
            .iter()
            .filter(|b| {
                let kl = b.key.to_ascii_lowercase();
                (kl.contains("5h") || kl.contains("five") || kl.contains("hourly") || kl.contains("short"))
                    || (b.reset_in_seconds.unwrap_or(999_999.0) <= 21600.0 && !is_weekly_key(&kl))
            })
            .min_by(|a, b| a.remaining_fraction.total_cmp(&b.remaining_fraction))
            .map(|b| b.remaining_fraction);

        let other_f = if week_f.is_none() && five_f.is_none() && !q.is_empty() {
            q.iter()
                .min_by(|a, b| a.remaining_fraction.total_cmp(&b.remaining_fraction))
                .map(|b| b.remaining_fraction)
        } else {
            None
        };

        let remain = p(&["context_window", "remaining_percentage"])
            .as_f64()
            .map(clamp_pct)
            .or_else(|| {
                p(&["context_window", "used_percentage"])
                    .as_f64()
                    .map(|u| clamp_pct(100.0 - u))
            });

        let sandbox = v.get("sandbox") == Some(&Value::Bool(true))
            || v.get("sandbox")
                .and_then(|s| s.get("enabled"))
                .is_some_and(|e| e == &Value::Bool(true));

        let cost = p(&["cost", "total_usd"]).as_f64().map(|c| {
            let clean = if c == 0.0 { 0.0 } else { c };
            format!("{clean:.2}")
        });

        let term_width = p(&["terminal_width"])
            .as_u64()
            .map(|n| n as usize)
            .or_else(|| {
                p(&["terminal_width"])
                    .as_f64()
                    .filter(|&n| n.is_finite() && n > 0.0)
                    .map(|n| n.floor() as usize)
            });

        Fields {
            cwd: alt(&[p(&["workspace", "current_dir"]), p(&["cwd"])]),
            vcs_branch: alt(&[p(&["vcs", "branch"])]),
            vcs_dirty: p(&["vcs", "dirty"]) == &Value::Bool(true),
            sandbox,
            model,
            cycle_mode: alt(&[p(&["cycle_mode"])]),
            confirm: p(&["tool_confirmation_pending"]) == &Value::Bool(true),
            week: week_f.map(|f| clamp_pct(f * 100.0)),
            five: five_f.map(|f| clamp_pct(f * 100.0)),
            other_quota: other_f.map(|f| clamp_pct(f * 100.0)),
            remain,
            cost,
            term_width,
        }
    }
}

/// Column budget per status row, preferring `terminal_width` from Antigravity
/// CLI's JSON payload and falling back to `COLUMNS`. `None` (unset, 0, invalid,
/// or too narrow) keeps output on a single unwrapped line.
fn wrap_width(json_width: Option<usize>, columns: Option<&str>) -> Option<usize> {
    let cols = json_width
        .filter(|&n| n > 0)
        .or_else(|| columns?.trim().parse::<usize>().ok().filter(|&n| n > 0))?;
    (cols > EDGE_MARGIN).then(|| cols - EDGE_MARGIN)
}

/// Terminal columns a segment occupies: ANSI SGR sequences stripped, wide
/// characters counted as two.
fn visible_width(s: &str) -> usize {
    use unicode_width::UnicodeWidthChar;
    let mut w = 0;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Skip `ESC [ params final-byte`.
            if chars.next() == Some('[') {
                for c in chars.by_ref() {
                    if ('\x40'..='\x7e').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        w += c.width().unwrap_or(0);
    }
    w
}

/// Join segments with the separator, starting a new row whenever the next
/// segment would not fit in `width` columns. Rows never begin or end with
/// a separator; a segment wider than `width` gets a row of its own.
fn layout(parts: &[String], width: Option<usize>) -> String {
    let Some(width) = width else { return parts.join(SEP) };
    let mut out = String::new();
    let mut line_w = 0;
    for p in parts {
        let w = visible_width(p);
        if out.is_empty() {
            line_w = w;
        } else if line_w + SEP_WIDTH + w <= width {
            out.push_str(SEP);
            line_w += SEP_WIDTH + w;
        } else {
            out.push('\n');
            line_w = w;
        }
        out.push_str(p);
    }
    out
}

fn clamp_pct(v: f64) -> i64 {
    (v.floor() as i64).clamp(0, 100)
}

/// jq `a // b // ""` followed by `-r` output.
fn alt(vals: &[&Value]) -> String {
    vals.iter()
        .find(|v| !matches!(v, Value::Null | Value::Bool(false)))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        })
        .unwrap_or_default()
}

fn add(parts: &mut Vec<String>, color: &str, text: &str) {
    if !text.is_empty() {
        parts.push(format!("\x1b[{color}m{text}{RST}"));
    }
}

fn shorten_home(cwd: &str, home: &str) -> String {
    match cwd.strip_prefix(home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => cwd.to_string(),
    }
}

/// Like bash's `$PWD`: keep logical path (symlinks preserved) when it resolves
/// to the current working directory.
fn logical_pwd() -> String {
    let real = env::current_dir().ok();
    if let Ok(pwd) = env::var("PWD") {
        if pwd.starts_with('/') {
            if let (Ok(a), Some(b)) = (std::fs::canonicalize(&pwd), real.as_ref()) {
                if &a == b {
                    return pwd;
                }
            }
        }
    }
    real.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn short_hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: buf is valid for buf.len() bytes; gethostname writes a NUL-terminated string on 0.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let name = String::from_utf8_lossy(&buf[..end]);
    name.split('.').next().unwrap_or("").to_string()
}

fn spawn_git(cwd: &str) -> Option<Child> {
    Command::new("git")
        .args([
            "--no-optional-locks",
            "-C",
            cwd,
            "status",
            "--porcelain=v2",
            "--branch",
            "--show-stash",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn wait_git(child: Child) -> Option<String> {
    let out = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Default, PartialEq)]
struct GitInfo {
    branch: String,
    ahead: i64,
    behind: i64,
    conflicted: u32,
    stash: bool,
    deleted: u32,
    renamed: u32,
    modified: u32,
    staged: u32,
    untracked: u32,
}

fn parse_porcelain(text: &str) -> Option<GitInfo> {
    let mut g = GitInfo::default();
    let mut oid = "";
    let mut head = "";
    for line in text.lines() {
        let mut f = line.split_whitespace();
        let (a, b) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
        match (a, b) {
            ("#", "branch.oid") => oid = f.next().unwrap_or(""),
            ("#", "branch.head") => head = f.next().unwrap_or(""),
            ("#", "branch.ab") => {
                g.ahead = awk_int(f.next().unwrap_or("").get(1..).unwrap_or(""));
                g.behind = awk_int(f.next().unwrap_or("").get(1..).unwrap_or(""));
            }
            ("#", "stash") => g.stash = true,
            ("u", _) => g.conflicted += 1,
            ("?", _) => g.untracked += 1,
            ("1" | "2", xy) => {
                let mut c = xy.chars();
                let x = c.next().unwrap_or(' ');
                let y = c.next().unwrap_or(' ');
                if x == 'R' || y == 'R' {
                    g.renamed += 1;
                }
                if x == 'D' || y == 'D' {
                    g.deleted += 1;
                }
                if y == 'M' || y == 'T' {
                    g.modified += 1;
                }
                if matches!(x, 'M' | 'A' | 'C' | 'T') {
                    g.staged += 1;
                }
            }
            _ => {}
        }
    }
    if head.is_empty() {
        return None;
    }
    g.branch = if head == "(detached)" {
        if !oid.is_empty() && oid != "(initial)" {
            oid.chars().take(7).collect()
        } else {
            "detached".to_string()
        }
    } else {
        head.to_string()
    };
    Some(g)
}

fn awk_int(s: &str) -> i64 {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

/// Space-joined Starship git segment: ` <branch> [<status>]`.
fn format_git(g: &GitInfo) -> String {
    let mut out = format!("\x1b[1;38;2;187;154;247m\u{e0a0} {}{RST}", g.branch);
    let mut s = String::new();
    if g.conflicted > 0 {
        s += &format!("={}", g.conflicted);
    }
    if g.stash {
        s += "≡";
    }
    if g.deleted > 0 {
        s += &format!("✘{}", g.deleted);
    }
    if g.renamed > 0 {
        s += &format!("»{}", g.renamed);
    }
    if g.modified > 0 {
        s += &format!("\x1b[{YEL}m!{}", g.modified);
    }
    if g.staged > 0 {
        s += &format!("{RST}\x1b[32m+{}{RST}\x1b[{YEL}m", g.staged);
    }
    if g.untracked > 0 {
        s += &format!("{RST}\x1b[38;2;247;118;142m?{}{RST}\x1b[{YEL}m", g.untracked);
    }
    match (g.ahead > 0, g.behind > 0) {
        (true, true) => s += &format!("⇕⇡{}⇣{}", g.ahead, g.behind),
        (true, false) => s += &format!("⇡{}", g.ahead),
        (false, true) => s += &format!("⇣{}", g.behind),
        _ => {}
    }
    if !s.is_empty() {
        out += &format!(" \x1b[{YEL}m[{s}]{RST}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clean_and_space_joined_dirty_git() {
        let clean = parse_porcelain("# branch.oid abc\n# branch.head main\n# branch.ab +0 -0\n").unwrap();
        assert_eq!(format_git(&clean), "\x1b[1;38;2;187;154;247m\u{e0a0} main\x1b[0m");

        let txt = "# branch.oid abc\n# branch.head dev\n# branch.ab +2 -3\n# stash 1\n\
                   1 .M N... 100644 100644 100644 a b f1\n\
                   1 M. N... 100644 100644 100644 a b f2\n\
                   1 D. N... 100644 000000 000000 a b f4\n\
                   2 R. N... 100644 100644 100644 a b R100 new\told\n\
                   u UU N... 100644 100644 100644 100644 a b c f5\n\
                   ? new1\n";
        let dirty = parse_porcelain(txt).unwrap();
        let rendered = format_git(&dirty);
        assert!(rendered.contains("\u{e0a0} dev\x1b[0m \x1b[1;38;2;224;175;104m["));
        assert!(!rendered.contains(" · "));
    }

    #[test]
    fn detached_and_initial() {
        let g = parse_porcelain("# branch.oid 0123456789abcdef\n# branch.head (detached)\n").unwrap();
        assert_eq!(g.branch, "0123456");
        let g = parse_porcelain("# branch.oid (initial)\n# branch.head (detached)\n").unwrap();
        assert_eq!(g.branch, "detached");
        assert!(parse_porcelain("").is_none());
    }

    #[test]
    fn model_and_tier_quota_selection() {
        let f = Fields::from_json(&json!({
            "workspace": {"current_dir": "/repo"},
            "sandbox": {"enabled": true},
            "model": {"id": "gemini-4-neon", "display_name": "Gemini 4 Neon", "effort": "High"},
            "cycle_mode": "accept-edits",
            "tool_confirmation_pending": true,
            "quota": {
                "gemini-carbon-5h": {"remaining_fraction": 0.12, "reset_in_seconds": 3600},
                "gemini-neon-5h": {"remaining_fraction": 0.779, "reset_in_seconds": 3600},
                "gemini-neon-weekly": {"remaining_fraction": 0.654, "reset_in_seconds": 400000},
                "gemini-neon-disabled": {"remaining_fraction": 0.01, "reset_in_seconds": 3600, "disabled": true}
            },
            "context_window": {"context_window_size": 1048576, "used_percentage": 14.2},
            "cost": {"total_usd": 0.4},
            "terminal_width": 120
        }));
        assert_eq!(f.cwd, "/repo");
        assert!(f.sandbox);
        assert_eq!(f.model, "Gemini 4 Neon high");
        assert_eq!(f.cycle_mode, "accept-edits");
        assert!(f.confirm);
        assert_eq!(f.week, Some(65));
        assert_eq!(f.five, Some(77));
        assert_eq!(f.other_quota, None);
        assert_eq!(f.remain, Some(85));
        assert_eq!(f.cost.as_deref(), Some("0.40"));
        assert_eq!(f.term_width, Some(120));
    }

    fn seg(color: &str, text: &str) -> String {
        format!("\x1b[{color}m{text}{RST}")
    }

    #[test]
    fn width_budget() {
        assert_eq!(wrap_width(None, None), None);
        assert_eq!(wrap_width(Some(0), None), None);
        assert_eq!(wrap_width(Some(4), None), None);
        assert_eq!(wrap_width(None, Some("0")), None);
        assert_eq!(wrap_width(None, Some("4")), None);
        assert_eq!(wrap_width(None, Some("junk")), None);
        assert_eq!(wrap_width(None, Some("120")), Some(116));
        assert_eq!(wrap_width(Some(100), Some("120")), Some(96));
    }

    #[test]
    fn visible_width_strips_ansi_and_counts_wide() {
        assert_eq!(visible_width(&seg("1;38;2;187;154;247", "\u{e0a0} main")), 6);
        assert_eq!(
            visible_width("\x1b[1;38;2;187;154;247m\u{e0a0} dev\x1b[0m \x1b[1;38;2;224;175;104m[≡✘1\x1b[0m\x1b[32m+1\x1b[0m]"),
            13
        );
        assert_eq!(visible_width("日本"), 4);
        assert_eq!(visible_width(SEP), SEP_WIDTH);
    }

    #[test]
    fn layout_wrapping() {
        let parts: Vec<String> = ["aaaa", "bbbb", "cccc", "dddd"].iter().map(|t| seg("33", t)).collect();
        assert_eq!(layout(&parts, None), parts.join(SEP));
        assert_eq!(layout(&parts, Some(100)), parts.join(SEP));
        // "aaaa · bbbb" is 11 columns; adding " · cccc" would make 18.
        let two = format!("{}{SEP}{}\n{}{SEP}{}", parts[0], parts[1], parts[2], parts[3]);
        assert_eq!(layout(&parts, Some(11)), two);
        assert_eq!(layout(&parts, Some(17)), two);
        // Oversize segment gets its own row.
        let big = vec![seg("33", "aa"), seg("36", "xxxxxxxxxxxx"), seg("33", "bb")];
        assert_eq!(layout(&big, Some(8)), format!("{}\n{}\n{}", big[0], big[1], big[2]));
        assert_eq!(layout(&[], Some(8)), "");
    }

    #[test]
    fn effort_dedup_and_boolean_sandbox() {
        let f1 = Fields::from_json(&json!({
            "sandbox": true,
            "model": {"display_name": "Gemini 4 Carbon (Medium)", "effort": "medium"}
        }));
        assert!(f1.sandbox);
        assert_eq!(f1.model, "Gemini 4 Carbon (Medium)");

        let f2 = Fields::from_json(&json!({
            "sandbox": false,
            "model": {"display_name": "Gemini 4 Carbon medium", "effort": "medium"},
            "quota": {"custom-bucket": {"remaining_fraction": 0.5, "reset_in_seconds": 50000}}
        }));
        assert!(!f2.sandbox);
        assert_eq!(f2.model, "Gemini 4 Carbon medium");
        assert_eq!(f2.other_quota, Some(50));
    }
}
