mod git;

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;

const URI: &str = concat!("ui://", env!("CARGO_PKG_NAME"), "/footer");
const CONTEXT_KEY: &str = "com.openai/codex-statusline-state";
const SEPARATOR: &str = " · ";

// Named colors use the terminal's ANSI palette, as the 16-color codes in the Claude Code and
// Antigravity status lines do, so they match under any terminal theme.
const CYAN: &str = "cyan"; // 36
const BLUE: &str = "blue"; // 34
const YELLOW: &str = "yellow"; // 33
pub(crate) const GREEN: &str = "green"; // 32
const RED: &str = "red"; // 31
// Codex has no bright black, so 90 stays the Tokyo Night hex.
pub(crate) const COMMENT: &str = "#414868";
// The other status lines use these Tokyo Night colors as truecolor.
pub(crate) const GIT_YELLOW: &str = "#e0af68";
pub(crate) const GIT_RED: &str = "#f7768e";
pub(crate) const MAGENTA: &str = "#bb9af7";
const ORANGE: &str = "#ff7814";

fn text(children: Vec<Value>, color: Option<&str>, bold: bool) -> Value {
    let mut props = serde_json::Map::new();
    if let Some(color) = color {
        props.insert("color".into(), json!(color));
    }
    if bold {
        props.insert("weight".into(), json!("bold"));
    }
    json!({ "type": "text", "props": props, "children": children })
}

fn add_segment(children: &mut Vec<Value>, segment: impl IntoIterator<Item = Value>) {
    let mut spans = segment.into_iter().peekable();
    if spans.peek().is_some() {
        if !children.is_empty() {
            children.push(text(vec![json!(SEPARATOR)], Some(COMMENT), false));
        }
        children.extend(spans);
    }
}

fn add_label(children: &mut Vec<Value>, label: &str, color: &str) {
    if !label.is_empty() {
        add_segment(children, [text(vec![json!(label)], Some(color), false)]);
    }
}

fn short_hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: buf is writable for the full length passed to gethostname.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&byte| byte == 0).unwrap_or(buf.len());
    let hostname = String::from_utf8_lossy(&buf[..end]);
    hostname.split('.').next().unwrap_or_default().to_owned()
}

fn display_path(cwd: &str) -> String {
    if let Some(home) = std::env::home_dir() {
        if let Some(suffix) = cwd.strip_prefix(home.to_string_lossy().as_ref()) {
            if suffix.is_empty() || suffix.starts_with('/') {
                return format!("~{suffix}");
            }
        }
    }
    cwd.to_owned()
}

fn remaining(used: f64) -> f64 {
    (100.0 - used).max(0.0)
}

fn add_limits(children: &mut Vec<Value>, state: &Value, model: &Value) {
    let Some(limits) = state["account"]["rate_limits"].as_array() else {
        return;
    };
    let model_bucket = model["id"].as_str().and_then(|id| {
        limits
            .iter()
            .find(|bucket| bucket["limit_id"].as_str() == Some(id))
    });
    let bucket = model_bucket
        .or_else(|| {
            limits
                .iter()
                .find(|bucket| bucket["limit_id"].as_str() == Some("codex"))
        })
        .or_else(|| limits.first());
    let Some(bucket) = bucket else {
        return;
    };

    for (minutes, label) in [(10080, "Wk"), (300, "5h")] {
        let used = [&bucket["secondary_limit"], &bucket["primary_limit"]]
            .into_iter()
            .find(|window| window["window_minutes"].as_i64() == Some(minutes))
            .and_then(|window| window["used_percent"].as_f64());
        if let Some(used) = used {
            add_label(
                children,
                &format!("{label} {:.0}%", remaining(used)),
                YELLOW,
            );
        }
    }
}

fn render(state: &Value) -> Value {
    let thread = &state["thread"];
    let mut children = Vec::new();
    add_label(&mut children, &short_hostname(), COMMENT);
    if let Some(cwd) = thread["workspace"]["cwd"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        add_label(&mut children, &display_path(cwd), CYAN);
        add_segment(&mut children, git::git_spans(Path::new(cwd)));
    }

    let model = &thread["model"];
    let mut model_label = model["display_name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Codex")
        .to_owned();
    if let Some(effort) = model["reasoning_level"].as_str().filter(|s| !s.is_empty()) {
        model_label.push(' ');
        model_label.push_str(effort);
    }
    add_label(&mut children, &model_label, BLUE);
    if matches!(model["service_tier"].as_str(), Some("fast" | "priority")) {
        add_label(&mut children, "Fast", ORANGE);
    }
    if let Some(label) = thread["permissions"]["display_name"].as_str() {
        add_label(&mut children, label, YELLOW);
    }
    let approval = &thread["approval"];
    if let Some(policy) = approval["policy"].as_str() {
        let label = match (policy, approval["reviewer"].as_str()) {
            ("on-request", Some("auto-review")) => "Approve for me",
            ("on-request", Some("user")) => "Ask for approval",
            _ => policy,
        };
        add_label(&mut children, label, YELLOW);
    }

    add_limits(&mut children, state, model);
    let usage = &thread["usage"];
    if let Some(used) = usage["context"]["used_percentage"].as_f64() {
        let left = remaining(used);
        let color = match left {
            l if l < 20.0 => RED,
            l if l < 50.0 => YELLOW,
            _ => GREEN,
        };
        add_label(&mut children, &format!("{left:.0}% context left"), color);
    }
    if let Some(cost) = usage["cost"]["total_cost_usd"].as_f64() {
        add_label(&mut children, &format!("${cost:.2}"), GREEN);
    }

    // A single inline text flow lets Codex reflow the styled spans at its actual footer width.
    text(children, None, false)
}

fn respond(method: &str, params: &Value) -> Result<Value, (i32, &'static str)> {
    const INVALID_PARAMS: (i32, &str) = (-32602, "Invalid parameters");
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": [{
            "name": "statusline",
            "title": "Codex status line",
            "description": "Render Git status and session details in the Codex footer.",
            "inputSchema": { "type": "object", "properties": {} },
            "_meta": { "openai/ui": { "entrypoints": [{ "type": "statusline", "resourceUri": URI }] } }
        }] })),
        "tools/call" => {
            if params["name"].as_str() != Some("statusline") {
                return Err(INVALID_PARAMS);
            }
            Ok(json!({ "content": [{
                "type": "text", "text": format!("The statusline resource is {URI}.")
            }] }))
        }
        "resources/list" => Ok(json!({ "resources": [{
            "name": "footer", "uri": URI, "mimeType": "application/json"
        }] })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "resources/read" => {
            if params["uri"].as_str() != Some(URI) {
                return Err(INVALID_PARAMS);
            }
            let tree = render(&params["_meta"][CONTEXT_KEY]);
            Ok(json!({ "contents": [{
                "uri": URI, "mimeType": "application/json", "text": tree.to_string()
            }] }))
        }
        _ => Err((-32601, "Method not found")),
    }
}

fn rpc_error(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn handle_message(line: &[u8]) -> Option<Value> {
    let Ok(request) = serde_json::from_slice::<Value>(line) else {
        return Some(rpc_error(&Value::Null, -32700, "Parse error"));
    };
    let Some(method) = request["method"].as_str() else {
        return Some(rpc_error(&Value::Null, -32600, "Invalid request"));
    };
    let id = request.get("id")?;
    Some(match respond(method, &request["params"]) {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => rpc_error(id, code, message),
    })
}

fn main() -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().split(b'\n') {
        if let Some(response) = handle_message(&line?) {
            serde_json::to_writer(&mut stdout, &response)?;
            writeln!(stdout)?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_keeps_styled_spans_in_one_wrapping_text_flow() {
        let request = json!({
            "id": 3,
            "method": "resources/read",
            "params": {
                "uri": URI,
                "_meta": { CONTEXT_KEY: {
                    "thread": {
                        "workspace": {"cwd": "/"},
                        "model": {"id": "selected", "display_name": "Example", "service_tier": "fast"},
                        "usage": {"context": {"context_window_size": 475000, "used_percentage": 18}}
                    },
                    "account": {"rate_limits": [
                        {"limit_id": "codex", "primary_limit": {"window_minutes": 10080, "used_percent": 23}},
                        {"limit_id": "selected", "primary_limit": {"window_minutes": 300, "used_percent": 3},
                         "secondary_limit": {"window_minutes": 10080, "used_percent": 16}}
                    ]}
                }}
            }
        });
        let response = handle_message(request.to_string().as_bytes()).unwrap();
        let resource = &response["result"]["contents"][0];
        let tree: Value = serde_json::from_str(resource["text"].as_str().unwrap()).unwrap();
        assert_eq!(tree["type"], "text");
        let fields: Vec<_> = tree["children"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["type"] == "text" && node["children"][0] != SEPARATOR)
            .map(|node| {
                (
                    node["children"][0].as_str().unwrap(),
                    node["props"]["color"].as_str().unwrap(),
                )
            })
            .collect();
        assert!(fields.ends_with(&[
            ("/", CYAN),
            ("Example", BLUE),
            ("Fast", ORANGE),
            ("Wk 84%", YELLOW),
            ("5h 97%", YELLOW),
            ("82% context left", GREEN),
        ]));
        assert!(!fields.iter().any(|(field, _)| field.contains("475")));
        assert!(tree["children"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["children"][0] == SEPARATOR)
            .all(|node| node["props"]["color"] == COMMENT));
    }
}
