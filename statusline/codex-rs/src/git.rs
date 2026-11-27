use crate::text;
use serde_json::{json, Value};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const GIT_TIMEOUT: Duration = Duration::from_millis(350);
const STATUS_COLOR: &str = "#e0af68";

pub(crate) fn git_spans(cwd: &Path) -> Vec<Value> {
    let Ok(output) = git_status(cwd) else {
        return Vec::new();
    };
    parse_porcelain(&String::from_utf8_lossy(&output))
        .map(|git| git.spans())
        .unwrap_or_default()
}

fn git_status(cwd: &Path) -> io::Result<Vec<u8>> {
    let mut child = Command::new("git")
        .args(["--no-optional-locks", "-C"])
        .arg(cwd)
        .args(["status", "--porcelain=v2", "--branch", "--show-stash"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = read_output(&mut child);
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn read_output(child: &mut Child) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + GIT_TIMEOUT;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    // SAFETY: stdout owns this descriptor. A nonblocking read lets us enforce the
    // deadline even when Git or its descendants hold the pipe open.
    if unsafe { libc::fcntl(stdout.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let mut output = Vec::new();
    let mut buf = [0; 4096];
    while Instant::now() < deadline {
        match stdout.read(&mut buf) {
            Ok(0) => {
                if let Some(status) = child.try_wait()? {
                    return if status.success() {
                        Ok(output)
                    } else {
                        Err(io::Error::other("Git status failed"))
                    };
                }
            }
            Ok(count) => {
                output.extend_from_slice(&buf[..count]);
                continue;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
            Err(err) => return Err(err),
        }
        thread::sleep(Duration::from_millis(1));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "Git status timed out",
    ))
}

#[derive(Default)]
struct GitInfo {
    branch: String,
    ahead: u32,
    behind: u32,
    conflicted: u32,
    stash: bool,
    deleted: u32,
    renamed: u32,
    modified: u32,
    staged: u32,
    untracked: u32,
}

// Follow the porcelain v2 fields used by the other Rust status lines in this repo.
fn parse_porcelain(output: &str) -> Option<GitInfo> {
    let mut git = GitInfo::default();
    let mut oid = "";
    let mut head = "";
    for line in output.lines() {
        let mut fields = line.split_ascii_whitespace();
        match (fields.next(), fields.next()) {
            (Some("#"), Some("branch.oid")) => oid = fields.next().unwrap_or_default(),
            (Some("#"), Some("branch.head")) => head = fields.next().unwrap_or_default(),
            (Some("#"), Some("branch.ab")) => {
                git.ahead = parse_count(fields.next(), '+');
                git.behind = parse_count(fields.next(), '-');
            }
            (Some("#"), Some("stash")) => git.stash = true,
            (Some("u"), _) => git.conflicted += 1,
            (Some("?"), _) => git.untracked += 1,
            (Some("1" | "2"), Some(xy)) => {
                let mut changes = xy.chars();
                let index = changes.next().unwrap_or('.');
                let worktree = changes.next().unwrap_or('.');
                git.renamed += u32::from(index == 'R' || worktree == 'R');
                git.deleted += u32::from(index == 'D' || worktree == 'D');
                git.modified += u32::from(matches!(worktree, 'M' | 'T'));
                git.staged += u32::from(matches!(index, 'A' | 'C' | 'M' | 'T'));
            }
            _ => {}
        }
    }
    git.branch = match head {
        "" => return None,
        "(detached)" if !oid.is_empty() && oid != "(initial)" => oid.chars().take(7).collect(),
        "(detached)" => "detached".into(),
        branch => branch.into(),
    };
    Some(git)
}

fn parse_count(field: Option<&str>, sign: char) -> u32 {
    field
        .and_then(|field| field.strip_prefix(sign))
        .and_then(|count| count.parse().ok())
        .unwrap_or_default()
}

fn styled(label: impl Into<String>, color: &str, bold: bool) -> Value {
    text(vec![json!(label.into())], Some(color), bold)
}

impl GitInfo {
    fn spans(&self) -> Vec<Value> {
        let mut status = Vec::new();
        for (symbol, count, color) in [
            ("=", self.conflicted, STATUS_COLOR),
            ("≡", u32::from(self.stash), STATUS_COLOR),
            ("✘", self.deleted, STATUS_COLOR),
            ("»", self.renamed, STATUS_COLOR),
            ("!", self.modified, STATUS_COLOR),
            ("+", self.staged, "green"),
            ("?", self.untracked, "#f7768e"),
        ] {
            if count > 0 {
                let label = if symbol == "≡" {
                    symbol.to_owned()
                } else {
                    format!("{symbol}{count}")
                };
                status.push(styled(label, color, symbol != "+" && symbol != "?"));
            }
        }
        let upstream = match (self.ahead, self.behind) {
            (0, 0) => None,
            (ahead, 0) => Some(format!("⇡{ahead}")),
            (0, behind) => Some(format!("⇣{behind}")),
            (ahead, behind) => Some(format!("⇕⇡{ahead}⇣{behind}")),
        };
        if let Some(label) = upstream {
            status.push(styled(label, STATUS_COLOR, true));
        }

        let mut spans = vec![styled(format!(" {}", self.branch), "#bb9af7", true)];
        if !status.is_empty() {
            spans.push(json!(" "));
            spans.push(styled("[", STATUS_COLOR, true));
            spans.extend(status);
            spans.push(styled("]", STATUS_COLOR, true));
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_renders_detached_head_and_dirty_status() {
        let git = parse_porcelain(
            "# branch.oid 0123456789abcdef\n# branch.head (detached)\n# branch.ab +2 -1\n\
             # stash 2\n1 MM tracked\n1 .D deleted\n2 R. renamed\nu UU conflict\n? untracked\n",
        )
        .unwrap();
        let label: String = git
            .spans()
            .iter()
            .map(|span| {
                span.as_str()
                    .or_else(|| span["children"][0].as_str())
                    .unwrap()
            })
            .collect();
        assert_eq!(label, " 0123456 [=1≡✘1»1!1+1?1⇕⇡2⇣1]");
        assert!(parse_porcelain("").is_none());
    }
}
