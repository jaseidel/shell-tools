# OpenCode

OpenCode V2 has no command-based status line setting. Its TUI accepts plugins that render into named slots. [plugin/tui.tsx](plugin/tui.tsx) replaces the footer row under the prompt (the `prompt.footer` slot) with the output of [opencode-statusline](../opencode-rs/src/main.rs). The result matches the Claude Code, Codex, and Antigravity status lines:

```
host · ~/path ·  branch [!1+2?3] · Model variant · shell · 81% left · $0.42
```

## Setup

1. Run `cargo install --path statusline/opencode-rs`.
2. Merge the [configuration fragment](cli.json) into `~/.config/opencode/cli.json`, using the absolute path of `statusline/opencode/plugin` for `package` and of `~/.cargo/bin/opencode-statusline` for `command`. OpenCode skips plugin paths that are files, so `package` must be the directory. OpenCode reloads `cli.json` while it runs.

If `command` is omitted, the plugin uses `opencode-statusline` from `PATH` and then `~/.cargo/bin/opencode-statusline`. The `interval` option sets how often, in milliseconds, the line refreshes to pick up Git changes (default 5000). The line also refreshes when the model, variant, session, context usage, cost, or footer width changes.

To restore the built-in footer, remove the plugin entry from `cli.json`.

## How it works

The plugin collects the values that only OpenCode knows into a JSON payload, then pipes it to the binary:

- `cwd`: the session's directory
- `model.display_name` and `model.variant`: the selected model and variant
- `mode`: `shell` while the prompt is in shell mode
- `context_window.remaining_percentage`: computed like OpenCode's own footer, from the latest assistant turn's tokens and the model's context limit
- `cost.total_cost_usd`: the session cost, sent only when above zero
- `width`: the footer's width in columns

The binary adds the hostname and Git status, then wraps segments onto extra rows when they exceed `width`. It runs in about 9 ms, most of it `git status`. The plugin converts the binary's ANSI colors into OpenTUI spans. The 16 basic colors use the terminal palette, and truecolor values are kept as-is. While a session is running, the plugin shows a spinner before the line, since replacing the footer also removes OpenCode's own spinner.

To test the binary on its own:

```sh
echo '{"cwd":"'"$PWD"'","model":{"display_name":"GPT-6.1","variant":"high"},"width":80}' | opencode-statusline
```

## Limitations

The plugin API does not expose these, so the line leaves them out:

- **Weekly and 5-hour limits:** OpenCode does not report provider rate limits.
- **Selected agent:** for example Build or Plan. The prompt already shows it.
- **Fast mode.**
- **Permission auto-accept state.**

Replacing the footer also hides OpenCode's subagent and goal counters, its shortcut hints, and its "esc again to interrupt" prompt. The keys still work.
