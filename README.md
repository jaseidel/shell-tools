# shell-tools

Personal CLI utilities and a proposed recovery setup for CLI tools and settings.

- `spotswap`: toggle Spotify output between the configured local and Sonos devices.
- `starship/starship.toml`: Starship prompt config (copy to `~/.config/starship.toml`), including git status counts and symbols.
- `claude-statusline/statusline-command.sh`: Claude Code status line script (copy to `~/.claude/statusline-command.sh`; set `statusLine.command` in `~/.claude/settings.json` to `bash ~/.claude/statusline-command.sh`). Git segment matches the Starship prompt: branch plus `[≡!2+1?3⇡1]` status.
- [CLI backup and recovery design](docs/cli-backup.md): packages, dotfiles,
  credentials, application state, and restore verification.

The recovery setup is a design; backups and automation are not yet configured.
