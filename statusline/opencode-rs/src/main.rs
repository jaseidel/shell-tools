//! OpenCode status line. Reads a JSON payload on stdin, written by the TUI
//! plugin in `statusline/opencode/plugin`, and prints the same ANSI-styled
//! segments as `claude-statusline` and `agy-statusline`. The plugin turns the
//! SGR sequences back into styled OpenTUI spans.
//!
//! Payload (every field optional):
//! `{"cwd": "/path", "model": {"display_name": "GPT-6.1", "variant": "high"},
//!   "mode": "shell", "context_window": {"remaining_percentage": 81.5},
//!   "cost": {"total_cost_usd": 0.42}, "width": 116}`
//!
//! The only child process is `git status`, started before anything else so it
//! runs while the rest of the line is assembled.

use serde_json::Value;
use std::env;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const RST: &str = "\x1b[0m";
const YEL: &str = "1;38;2;224;175;104"; // bold #e0af68
const SEP: &str = "\x1b[90m · \x1b[0m";
const SEP_WIDTH: usize = 3;

fn main() {
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let input: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let f = Fields::from_json(&input);

    let home = env::var("HOME").unwrap_or_default();
    let cwd = if f.cwd.is_empty() {
        env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        f.cwd.clone()
    };

    // Start git first; everything below overlaps with it.
    let git = if !cwd.is_empty() && Path::new(&cwd).is_dir() {
        spawn_git(&cwd)
    } else {
        None
    };

    let mut parts: Vec<String> = Vec::with_capacity(10);
    add(&mut parts, "90", &short_hostname());
    add(&mut parts, "36", &shorten_home(&cwd, &home));

    if let Some(info) = git.and_then(wait_git).as_deref().and_then(parse_porcelain) {
        push_git(&mut parts, &info);
    }

    if !f.model.is_empty() {
        let m = if f.variant.is_empty() {
            f.model.clone()
        } else {
            format!("{} {}", f.model, f.variant)
        };
        add(&mut parts, "34", &m);
    }

    add(&mut parts, "33", &f.mode);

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

    let out = layout(&parts, f.width);
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

#[derive(Debug, Default, PartialEq)]
struct Fields {
    cwd: String,
    model: String,
    variant: String,
    mode: String,
    remain: Option<i64>,
    cost: Option<String>,
    width: Option<usize>,
}

impl Fields {
    fn from_json(v: &Value) -> Self {
        let p = |path: &[&str]| -> &Value {
            path.iter().fold(v, |cur, k| cur.get(k).unwrap_or(&Value::Null))
        };
        let s = |path: &[&str]| p(path).as_str().unwrap_or_default().to_string();
        let variant = s(&["model", "variant"]);
        let mode = s(&["mode"]);
        Fields {
            cwd: s(&["cwd"]),
            model: s(&["model", "display_name"]),
            variant: if variant == "default" { String::new() } else { variant },
            mode: if mode == "normal" { String::new() } else { mode },
            remain: p(&["context_window", "remaining_percentage"])
                .as_f64()
                .map(|r| r.clamp(0.0, 100.0).floor() as i64),
            cost: p(&["cost", "total_cost_usd"])
                .as_f64()
                .filter(|c| *c > 0.0)
                .map(|c| jq_num((c * 100.0).round() / 100.0)),
            width: p(&["width"]).as_u64().filter(|w| *w > 0).map(|w| w as usize),
        }
    }
}

/// Format a number the way jq 1.7 does (and so the way the Claude Code status
/// line prints cost): integers without a fraction, otherwise the shortest
/// round-trip representation.
fn jq_num(x: f64) -> String {
    if x.is_finite() && x.fract() == 0.0 && x.abs() < 1e17 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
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

fn add(parts: &mut Vec<String>, color: &str, text: &str) {
    if !text.is_empty() {
        parts.push(format!("\x1b[{color}m{text}{RST}"));
    }
}

fn shorten_home(cwd: &str, home: &str) -> String {
    match cwd.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => cwd.to_string(),
    }
}

fn short_hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: buf is valid for buf.len() bytes; gethostname NUL-terminates on success.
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
        .args(["--no-optional-locks", "-C", cwd, "status", "--porcelain=v2", "--branch", "--show-stash"])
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

/// Parser for `git status --porcelain=v2 --branch --show-stash`, shared in
/// behaviour with the Claude Code and Antigravity status lines.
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
                g.ahead = leading_int(f.next().unwrap_or("").get(1..).unwrap_or(""));
                g.behind = leading_int(f.next().unwrap_or("").get(1..).unwrap_or(""));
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

/// Leading integer digits, else 0.
fn leading_int(s: &str) -> i64 {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

fn push_git(parts: &mut Vec<String>, g: &GitInfo) {
    // bold #bb9af7, U+E0A0 branch glyph
    parts.push(format!("\x1b[1;38;2;187;154;247m\u{e0a0} {}{RST}", g.branch));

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
        parts.push(format!("\x1b[{YEL}m[{s}]{RST}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clean_branch() {
        let g = parse_porcelain("# branch.oid abc\n# branch.head main\n# branch.ab +0 -0\n").unwrap();
        assert_eq!(g.branch, "main");
        assert_eq!((g.ahead, g.behind), (0, 0));
    }

    #[test]
    fn dirty_tree() {
        let txt = "# branch.oid abc\n# branch.head dev\n# branch.ab +2 -3\n# stash 1\n\
                   1 .M N... 100644 100644 100644 a b f1\n\
                   1 M. N... 100644 100644 100644 a b f2\n\
                   1 MM N... 100644 100644 100644 a b f3\n\
                   1 D. N... 100644 000000 000000 a b f4\n\
                   2 R. N... 100644 100644 100644 a b R100 new\told\n\
                   u UU N... 100644 100644 100644 100644 a b c f5\n\
                   ? new1\n? new2\n";
        let g = parse_porcelain(txt).unwrap();
        assert_eq!(
            g,
            GitInfo {
                branch: "dev".into(),
                ahead: 2,
                behind: 3,
                conflicted: 1,
                stash: true,
                deleted: 1,
                renamed: 1,
                modified: 2,
                staged: 2,
                untracked: 2,
            }
        );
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
    fn fields() {
        let f = Fields::from_json(&json!({
            "cwd": "/x",
            "model": {"display_name": "GPT-6.1 Terra", "variant": "medium"},
            "mode": "shell",
            "context_window": {"remaining_percentage": 19.9},
            "cost": {"total_cost_usd": 1.234},
            "width": 80
        }));
        assert_eq!(
            f,
            Fields {
                cwd: "/x".into(),
                model: "GPT-6.1 Terra".into(),
                variant: "medium".into(),
                mode: "shell".into(),
                remain: Some(19),
                cost: Some("1.23".into()),
                width: Some(80),
            }
        );
    }

    #[test]
    fn field_defaults_and_filters() {
        let f = Fields::from_json(&json!({
            "model": {"display_name": "M", "variant": "default"},
            "mode": "normal",
            "context_window": {"remaining_percentage": -3},
            "cost": {"total_cost_usd": 0},
            "width": 0
        }));
        assert_eq!(f.variant, "");
        assert_eq!(f.mode, "");
        assert_eq!(f.remain, Some(0));
        assert_eq!(f.cost, None); // subscription models report zero cost
        assert_eq!(f.width, None);
        assert_eq!(Fields::from_json(&Value::Null), Fields::default());
    }

    #[test]
    fn number_formatting() {
        assert_eq!(jq_num((0.07f64 * 100.0).round() / 100.0), "0.07");
        assert_eq!(jq_num(2.0), "2");
        assert_eq!(jq_num(1.5), "1.5");
    }

    fn seg(color: &str, text: &str) -> String {
        format!("\x1b[{color}m{text}{RST}")
    }

    #[test]
    fn visible_width_strips_ansi_and_counts_wide() {
        assert_eq!(visible_width(&seg("1;38;2;187;154;247", "\u{e0a0} main")), 6);
        assert_eq!(visible_width("\x1b[1;38;2;224;175;104m[≡✘1\x1b[0m\x1b[32m+1\x1b[0m]"), 7);
        assert_eq!(visible_width("日本"), 4);
        assert_eq!(visible_width(SEP), SEP_WIDTH);
    }

    #[test]
    fn layout_wrapping() {
        let parts: Vec<String> = ["aaaa", "bbbb", "cccc", "dddd"].iter().map(|t| seg("33", t)).collect();
        assert_eq!(layout(&parts, None), parts.join(SEP));
        assert_eq!(layout(&parts, Some(100)), parts.join(SEP));
        let two = format!("{}{SEP}{}\n{}{SEP}{}", parts[0], parts[1], parts[2], parts[3]);
        assert_eq!(layout(&parts, Some(11)), two);
        assert_eq!(layout(&parts, Some(17)), two);
        let big = vec![seg("33", "aa"), seg("36", "xxxxxxxxxxxx"), seg("33", "bb")];
        assert_eq!(layout(&big, Some(8)), format!("{}\n{}\n{}", big[0], big[1], big[2]));
        assert_eq!(layout(&[], Some(8)), "");
    }

    #[test]
    fn home_shortening() {
        assert_eq!(shorten_home("/Users/a/x", "/Users/a"), "~/x");
        assert_eq!(shorten_home("/Users/a", "/Users/a"), "~");
        assert_eq!(shorten_home("/Users/ab", "/Users/a"), "/Users/ab");
        assert_eq!(shorten_home("/tmp", "/Users/a"), "/tmp");
    }
}
