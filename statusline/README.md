# Statusline integrations

| Tool | Files and setup |
| --- | --- |
| Codex | Merge the [configuration fragment](codex/config.toml) into `~/.codex/config.toml`, set the absolute path to [statusline.py](codex/statusline.py), and start a new Codex CLI session with `python3` and `starship` on `PATH`. The custom Codex statusline uses Starship for Git branch and status. Set `status_line_provider = "default"` in `[tui]` to restore the built-in statusline. |
| Claude Code | Run `cargo install --path statusline/claude-rs` and set `statusLine.command` in `~/.claude/settings.json` to the absolute path of `~/.cargo/bin/claude-statusline` (~9 ms per render, of which ~8 ms is `git status`). [claude-rs](claude-rs/src/main.rs) is a Rust port of [statusline-command.sh](claude/statusline-command.sh) with byte-identical output; `statusline/claude-rs/parity.sh` checks this against the script. To use the script instead (~33 ms, needs `jq`), copy it to `~/.claude/statusline-command.sh` and set the command to `bash ~/.claude/statusline-command.sh`. |
| Antigravity | Link [agy-statusline](antigravity/agy-statusline) to `~/.local/bin/agy-statusline`. In Antigravity CLI, run `/statusline` followed by the absolute path to the executable. The script uses `jq` and Git. |
| OpenCode | See the [OpenCode directory](opencode/README.md). |
| Starship | Copy [starship.toml](starship/starship.toml) to `~/.config/starship.toml` for the prompt and Git status formatting. |
