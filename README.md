# shell-tools

Personal CLI utilities and a proposed recovery setup for CLI tools and settings.

- `spotswap`: toggle Spotify output between the configured local and Sonos devices.
- `starship/starship.toml`: Starship prompt config (copy to `~/.config/starship.toml`), including git status counts and symbols.
- `claude-statusline/statusline-command.sh`: Claude Code status line script (copy to `~/.claude/statusline-command.sh`; set `statusLine.command` in `~/.claude/settings.json` to `bash ~/.claude/statusline-command.sh`). Git segment matches the Starship prompt: branch plus `[≡!2+1?3⇡1]` status.
- [Codex status line](codex-statusline/config.toml) renders the active Starship prompt’s `git_branch` and `git_status` modules in the Codex CLI footer. Merge the fragment into `~/.codex/config.toml`, set the absolute script path, and start a new Codex CLI session with `python3` and `starship` on `PATH`. The custom footer uses the session fields Codex exposes to MCP providers. Set `status_line_provider = "default"` in `[tui]` to switch back to the built-in footer.
- [CLI backup and recovery design](docs/cli-backup.md): packages, dotfiles,
  credentials, application state, and restore verification.

The recovery setup is a design; backups and automation are not yet configured.
