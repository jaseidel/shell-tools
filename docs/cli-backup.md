# CLI backup and recovery design

Status: proposed, 2026-10-30. No home-directory files have been imported,
no packages installed, and no backup jobs configured.

## Recommendation

Use this repository as the recovery recipe: Homebrew manifests for packages,
chezmoi for reviewed configuration, and restic for encrypted file backups stored
outside this computer. Git history makes settings reviewable; encrypted snapshots
recover files and state that do not belong in Git.

The inspected computer runs macOS with Homebrew at `/opt/homebrew`. If Linux is
also a target, inventory that machine separately. Share portable settings, with
OS-specific package lists and templates for paths and machine differences.

## What must be covered

| Category | Proposed treatment |
| --- | --- |
| Homebrew tools and taps | Per-platform Brewfile; record installed versions separately |
| Other packages | Inventory pipx, uv tools, npm globals, Cargo installs and standalone installers; preserve install source and options |
| Shell | Review `.zshrc`, `.zprofile`, `.zshenv`, Bash startup files and their sourced files; put portable portions in chezmoi |
| Tool settings | Review Git, Starship, Neovim, micro and individual CLI configs; import selected files |
| Personal scripts | Keep source in this repo; preserve executable modes; recreate links under `~/.local/bin` |
| Credentials | Prefer reauthentication or 1Password references; encrypted backup for keys/files that must survive |
| Application state | Encrypted backup for selected AI histories, local databases, custom skills, hooks and other valuable state |
| Services and environment | Document PATH order, environment variable names, Homebrew services, launch agents or systemd user units, cron and login setup |
| OS preferences | Explicitly inventory relevant macOS defaults/Keychain dependencies or Linux desktop/system settings; dotfiles alone do not cover them |

Observed config directories include `gh`, `herdr`, `himalaya`, `micro`, `nvim`,
`op`, `spotify-player` and `todoist-cli`. Their existence does not establish that
every file inside should be tracked. Mail and authentication configs need special
review. `.codex`, `.claude`, `.hermes` and tool-specific application-support
locations also need coverage review; do not import these trees wholesale into Git.

The current PATH includes tools in `~/.local/bin`: some are scripts, some symlinks
into app bundles or package environments. Restoring the links alone will not
restore their targets. Record standalone tool installers and regenerate links.
The active npm is outside Homebrew, so a Brewfile alone would miss that setup.
Todoist was migrated from npm to Homebrew on 2026-10-30; `td` now resolves to
`/opt/homebrew/bin/td` (5.8.4). The existing zsh function still obtains its token
through 1Password and invokes `td` from PATH. Update with
`brew upgrade todoist-cli`.

## Proposed repository layout

```text
shell-tools/
  spotswap
  .chezmoiroot                # contains: dotfiles
  dotfiles/                  # chezmoi source, reviewed files only
    dot_zshrc.tmpl
    dot_config/
      starship.toml
      nvim/
  packages/
    macos/Brewfile
    linux/Brewfile            # only after inventorying a Linux host
    manual-tools.md          # standalone installers, sources, version policy
  inventory/<machine>/       # reviewed package/version and service metadata
  backup/
    includes.example         # home-relative paths; rendered to absolute paths
    excludes.example         # caches, sockets, downloads, rebuildable runtimes
  bin/
    cli-inventory
    cli-backup
    cli-restore
  docs/cli-backup.md
```

Only the documentation exists today. `.chezmoiroot` would let chezmoi manage the
`dotfiles/` subdirectory while preserving scripts and documentation at repo root.
Use the existing checkout as chezmoi's source directory; avoid a second divergent
clone. Machine-specific values belong in templates/local data, not hardcoded
usernames, Homebrew prefixes or device names shared across machines.

## Capture and maintenance workflow

1. Inventory each machine. Export Homebrew packages with `brew bundle dump` into
   a staging location, then review the manifest before adding it to the repo.
   Keep a raw installed-version report too. Inventory non-Brew packages with
   `pipx list --json`, `uv tool list`, `npm list --global --depth=0 --json`, and
   `cargo install --list` where installed. Record each manager's executable,
   prefix and runtime, since a single manager may have multiple installations.
2. Review shell startup files and sourced dependencies. Classify config files as
   portable, machine-specific, secret-bearing, disposable or valuable state.
   Import a small initial set into chezmoi, inspect its diff, then expand coverage.
   Git config includes, external editor plugins and untracked local scripts count.
3. Keep tokens, SSH private keys, `.env` files and authentication databases out of
   plaintext Git, including a private repo. Use 1Password references or encrypted
   snapshots. Secret scanning before commits is a secondary check, not a substitute
   for selecting files deliberately. Never automatically commit a raw config dump.
4. Back up valuable config and state directly from the home directory with restic,
   plus this working checkout (including uncommitted scripts). Use a reviewed
   include list and exclude regenerable caches/runtimes. Preserve symlink targets
   separately when outside included paths. Quiesce tools or use supported database
   exports for changing databases; a live file copy may be inconsistent.
5. Run encrypted backup daily with launchd on macOS or a systemd user timer on
   Linux. Record exit status and last successful snapshot; report partial or failed
   runs. Refresh package inventory weekly and after intentional tool changes;
   review and push Git changes explicitly.

Suggested retention: 14 daily, 8 weekly and 12 monthly snapshots per machine.
Start with an external drive and an independent offsite repository, each with
retention configured deliberately. Monitor the age of each destination's newest
snapshot. Keep the restic password and repository location in 1Password, with a
recovery path available if this computer is lost. Do not make the only copy of
the password part of the encrypted backup it unlocks.

Homebrew manifests reinstall available releases; they are not exact binary
snapshots. Installed-version reports are diagnostic evidence, not a guarantee
that old releases remain obtainable. Recreate package environments instead of
copying the Homebrew Cellar or virtual environments between architectures.

## Restore procedure and acceptance checks

1. On a clean user account or replacement machine, recover Git and backup access
   independently. Install Homebrew, chezmoi and restic using trusted installers.
2. Clone this repo. Install the matching OS Brewfile with
   `brew bundle install --no-upgrade --file=packages/macos/Brewfile` (use the Linux
   manifest on Linux). Restore other tools from their recorded installation sources.
3. Configure chezmoi to use this checkout, inspect `chezmoi diff`, and apply the
   reviewed settings. Preserve existing destination files before overwriting them.
   Recreate script links using the new checkout's actual path.
4. Run `restic snapshots`, select the intended host/snapshot, and restore to a
   separate staging directory first. Recover missing config and state selectively;
   preserve private-file permissions. Reauthenticate services where appropriate.
   macOS Keychain entries may require a separate recovery mechanism or fresh login.
5. Start a fresh shell. Check PATH order, expected command versions, prompt,
   editor plugins, sourced files, script links, and individually required services.
   Verify that sensitive files did not land in Git. Avoid automatically restarting
   ongoing sessions or services during restore.
6. Run `restic check` regularly and schedule full data verification according to
   repository size. Quarterly, repeat a restore into an isolated account/VM and
   verify representative files and command behavior. Record date and gaps.

Success means recovering the working CLI environment on a clean account, with
working credentials and services—not merely producing a manifest or a snapshot.

## Implementation order and open choices

First implement inventory and reviewed package manifests, then adopt a small
dotfile set. Next configure encrypted backups and test a staged restore. Enable
scheduling only after that manual end-to-end run succeeds.

Still to select: Mac versus Linux scope, encrypted backup destinations, which
histories/state to retain, and whether recovery needs exact legacy versions.
This is a CLI recovery plan; full operating-system disaster recovery remains a
separate machine-backup concern.

## References

- [Homebrew Bundle](https://docs.brew.sh/Brew-Bundle-and-Brewfile)
- [chezmoi machine differences](https://www.chezmoi.io/user-guide/manage-machine-to-machine-differences/)
- [chezmoi source subdirectory](https://www.chezmoi.io/reference/special-files/chezmoiroot/)
- [chezmoi secret handling](https://www.chezmoi.io/user-guide/encryption/)
- [restic backup, restore and verification](https://restic.readthedocs.io/en/stable/010_introduction.html)
- [restic retention](https://restic.readthedocs.io/en/stable/060_forget.html)
