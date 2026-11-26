"""Render the Codex footer with Git modules from the active Starship prompt."""

import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys


URI = "ui://starship-statusline/footer"
TOOL = {
    "name": "statusline",
    "title": "Starship Git status",
    "description": "Render Starship Git status and session details in the Codex footer.",
    "inputSchema": {"type": "object", "properties": {}},
    "_meta": {
        "openai/ui": {"entrypoints": [{"type": "statusline", "resourceUri": URI}]}
    },
}


SGR = re.compile(r"\x1b\[([0-9;]*)m")
ANSI_COLORS = ("black", "red", "green", "yellow", "blue", "magenta", "cyan", "white")


def colored(text, color, weight=None):
    props = {"color": color} if color else {}
    if weight:
        props["weight"] = weight
    return {"type": "text", "props": props, "children": [text]}


def starship_spans(output):
    """Translate the SGR styles used by the two configured Git modules."""
    spans = []
    color, weight = None, None
    parts = SGR.split(output)
    for chunk, sgr in zip(parts[::2], parts[1::2] + [None]):
        if chunk:
            spans.append(colored(chunk, color, weight) if color or weight else chunk)
        if sgr is None:
            break
        codes = [int(code or 0) for code in sgr.split(";")]
        while codes:
            code = codes.pop(0)
            if code == 0:
                color, weight = None, None
            elif code == 1:
                weight = "bold"
            elif code == 22:
                weight = None
            elif 30 <= code <= 37:
                color = ANSI_COLORS[code - 30]
            elif code == 39:
                color = None
            elif code == 38 and codes[:1] == [2] and len(codes) >= 4:
                color = "#{:02x}{:02x}{:02x}".format(*codes[1:4])
                del codes[:4]
    return spans


def git_segment(cwd):
    spans = []
    for module in ("git_branch", "git_status"):
        try:
            result = subprocess.run(
                ["starship", "module", module, "--path", cwd],
                cwd=cwd,
                env={**os.environ, "TERM": "xterm-256color"},
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                encoding="utf-8",
                errors="replace",
                timeout=0.35,
                check=True,
            )
        except (OSError, subprocess.SubprocessError):
            break
        spans.extend(starship_spans(result.stdout))
    if spans and isinstance(spans[-1], str):
        spans[-1] = spans[-1].rstrip()
        if not spans[-1]:
            spans.pop()
    return spans


def render(state):
    """Return the UI tree for this resource read's thread."""
    thread = state.get("thread", {})
    children = []

    def add(value, color):
        if not value:
            return
        if children:
            children.append(" · ")
        children.extend(value if isinstance(value, list) else [colored(value, color)])

    add(socket.gethostname().partition(".")[0], "status-metadata")
    if cwd := thread.get("workspace", {}).get("cwd"):
        home = str(Path.home())
        display_path = cwd
        if cwd == home or cwd.startswith(home + "/"):
            display_path = "~" + cwd[len(home):]
        add(display_path, "status-path")
        add(git_segment(cwd), "status-branch")

    model = thread.get("model", {})
    model_label = model.get("display_name") or "Codex"
    if effort := model.get("reasoning_level"):
        model_label += f" {effort}"
    add(model_label, "status-model")
    if model.get("service_tier") in ("fast", "priority"):
        add("Fast", "status-mode")
    add(thread.get("permissions", {}).get("display_name"), "status-mode")
    approval = thread.get("approval", {})
    approval_label = approval.get("policy")
    if approval_label == "on-request":
        approval_label = {
            "auto-review": "Approve for me",
            "user": "Ask for approval",
        }.get(approval.get("reviewer"), approval_label)
    add(approval_label, "status-mode")

    # Codex can report separate limit buckets for different models.
    limits = state.get("account", {}).get("rate_limits", [])
    bucket = next((limit for limit in limits if limit.get("limit_id") == model.get("id")), None)
    if bucket is None:
        bucket = next((limit for limit in limits if limit.get("limit_id") == "codex"), None)
    if bucket is None and limits:
        bucket = limits[0]
    if bucket:
        windows = {
            window.get("window_minutes"): window
            for window in (bucket.get("primary_limit"), bucket.get("secondary_limit"))
            if window
        }
        for minutes, label in ((10080, "weekly"), (300, "5h")):
            if window := windows.get(minutes):
                add(f"{label} {max(0, 100 - window['used_percent']):.0f}%", "status-limit")

    usage = thread.get("usage", {})
    context = usage.get("context", {})
    if size := context.get("context_window_size"):
        add(f"{size / 1_000:g}k ctx", "status-metadata")
    if (used := context.get("used_percentage")) is not None:
        add(f"{max(0, 100 - used):.0f}% context left", "status-usage")
    if (cost := usage.get("cost", {}).get("total_cost_usd")) is not None:
        add(f"${cost:.2f}", "status-usage")

    return {"type": "row", "props": {"gap": 0, "wrap": "wrap"}, "children": children}


def respond(method, params):
    if method == "initialize":
        return {
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {"name": "starship-statusline", "version": "1.0"},
        }
    if method == "ping":
        return {}
    if method == "tools/list":
        return {"tools": [TOOL]}
    if method == "tools/call":
        if params.get("name") != TOOL["name"]:
            raise ValueError("Unknown tool name")
        return {
            "content": [{"type": "text", "text": f"The statusline resource is {URI}."}]
        }
    if method == "resources/list":
        return {
            "resources": [
                {"name": "footer", "uri": URI, "mimeType": "application/json"}
            ]
        }
    if method == "resources/templates/list":
        return {"resourceTemplates": []}
    if method == "resources/read":
        if params.get("uri") != URI:
            raise ValueError("Unknown resource URI")
        state = params.get("_meta", {}).get("com.openai/codex-statusline-state", {})
        return {
            "contents": [
                {
                    "uri": URI,
                    "mimeType": "application/json",
                    "text": json.dumps(render(state), ensure_ascii=False),
                }
            ]
        }
    raise KeyError(method)


def main():
    for line in sys.stdin.buffer:
        reply = {"jsonrpc": "2.0", "id": None}
        try:
            request = json.loads(line)
            if not isinstance(request, dict) or not isinstance(
                request.get("method"), str
            ):
                reply["error"] = {"code": -32600, "message": "Invalid request"}
            elif "id" not in request:
                continue
            else:
                reply["id"] = request["id"]
                reply["result"] = respond(request["method"], request.get("params", {}))
        except json.JSONDecodeError:
            reply["error"] = {"code": -32700, "message": "Parse error"}
        except KeyError:
            reply["error"] = {"code": -32601, "message": "Method not found"}
        except (TypeError, ValueError, AttributeError):
            reply["error"] = {"code": -32602, "message": "Invalid parameters"}
        print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
