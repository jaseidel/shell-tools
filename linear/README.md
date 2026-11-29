# Linear agents in Rex

Open a Linear issue in Claude Code, Codex, Antigravity or OpenCode, in a single Rex tab.

## How it works

1. In Linear, **Work on issue** (W, then O) > **Custom script** writes a `.command` file. The file exports `LINEAR_PROMPT`, `LINEAR_ISSUE_IDENTIFIER` and `LINEAR_WORK_DIR`, changes to the repo, and runs `linear-rex`. Linear then opens the file with the macOS default `.command` handler.
2. [`rex-open-command`](rex-open-command), run by `~/Applications/Rex Command Opener.app` (the default `.command` handler), opens the file in a new tab in the Rex session `linear`.
3. [`linear-rex`](linear-rex) shows a picker in that tab and replaces itself with the chosen agent. It renames the tab to the issue and agent, such as `JAS-8 codex`. When the agent exits, the tab drops to a login shell in the repo.

```text
Open JAS-8 with:
  * 1) Claude
    2) Codex
    3) Antigravity
    4) OpenCode
Choose 1-4, Enter for Claude, q to cancel:
```

Press a number to choose an agent. Enter picks the agent you chose last time, which is stored in `~/.local/state/linear-rex/last-agent`. Each agent starts with Linear's prompt:

| Agent | Command |
| --- | --- |
| Claude | `claude "$prompt"` |
| Codex | `codex "$prompt"` |
| Antigravity | `agy --prompt-interactive "$prompt"` |
| OpenCode | `opencode --prompt "$prompt"` |

To skip the picker, pass `--agent NAME` or set `LINEAR_REX_AGENT=NAME`. Linear doesn't pass either one, so they're for manual runs.

When `linear-rex` runs outside Rex (no `REX_BLOCK`), for example because Ghostty is the chosen terminal, it opens one Rex tab that runs the picker, then exits.

## Setup

```sh
ln -sf "$PWD/linear/linear-rex" ~/.local/bin/linear-rex
ln -sf "$PWD/linear/rex-open-command" ~/.local/bin/rex-open-command
```

`~/.linear/coding-tools.json`:

```json
{
  "openIssue": {
    "path": "/Users/jaseidel/.local/bin/linear-rex",
    "args": [],
    "env": ["LINEAR_PROMPT", "LINEAR_ISSUE_IDENTIFIER", "LINEAR_WORK_DIR"]
  }
}
```

In the Linear desktop app, turn on **Custom script** under Settings > Code & reviews > Configure coding tools, and leave the terminal on the system default. Linear's built-in Claude Code, Codex and OpenCode tools also open in a single Rex tab through `rex-open-command`, but they skip the picker.

Both scripts call `rex` by its absolute path inside the Rex Server bundle and use `/usr/bin/jq`.
