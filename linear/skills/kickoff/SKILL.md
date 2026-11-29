---
name: kickoff
description: List my open Linear issues, or start a terminal coding agent (Claude, Codex, Antigravity, OpenCode) on one in a new Rex tab on this Mac. Use when the user types /kickoff, or asks to kick off, start, dispatch or hand off a Linear issue (e.g. "kick off JAS-12 with codex", "what's in my Linear queue?").
argument-hint: "[ISSUE-ID ...] [claude|codex|agy|opencode] [--focus] [--force]"
---

# Kickoff

Dispatch Linear issues to coding agents that run in their own Rex tabs (session `linear`). The user is often on their phone in the Rex app, so keep replies short and scannable.

Use the Linear MCP tools (`list_issues`, `get_issue`, `list_comments`, `list_issue_statuses`, `save_issue`) and the `linear-kickoff` helper (`~/.local/bin/linear-kickoff`; run `linear-kickoff --help` for details).

## Parse the arguments

- Issue IDs look like `ABC-123`. There may be several.
- Agent: `claude`, `codex`, `agy` (or `antigravity`), `opencode`. If none is given, use the contents of `~/.local/state/linear-rex/last-agent`, or `claude` if that file is missing.
- `--focus` shows the new tab in the Rex apps. Without it, the user stays in this tab.
- `--force` starts a second tab for an issue that is already running.

## No issue ID: list the queue

List issues assigned to me that are not completed or canceled. Prefer started, then unstarted, then backlog; within each, sort by priority. Show at most 15 rows as a compact numbered list:

```
1. JAS-12  Fix codex status line width   In Progress · High · Shell Tools
2. JAS-14  Add opencode picker colors    Todo · Medium
```

End with one line such as: `Reply with numbers or IDs (and an agent) to kick off.` If the user replies with numbers, map them to the IDs from this list.

## With issue IDs: start each one

For each issue:

1. **Fetch.** Get the issue: identifier, title, URL, description, state, team key, project name, git branch name, and GitHub attachments or PR links. Get its comments too.
2. **Find the repo.** Run:
   ```sh
   linear-kickoff repo --project "<project name>" --team <TEAM KEY> --github <github url> ...
   ```
   Leave out any flag whose value is missing. On exit 0, use the printed path. On exit 3, show the candidates as a numbered list and ask which repo to use. Then save the answer with `linear-kickoff remember --project "<project name>" <path>`. If the issue has no project, use `--team <TEAM KEY>`. Saving means the next issue resolves on its own.
3. **Write the prompt** to `$TMPDIR/kickoff-<ID>.md` with the file-writing tool, not a shell heredoc:
   ```
   Work on Linear issue <ID>: <title>
   <url>

   <description, verbatim>

   Comments (oldest first):
   - <author>, <date>: <body>

   Branch: <git branch name>
   Reference <ID> in commit messages and the pull request.
   ```
   Include every comment, unless there are more than about 20; then keep the newest 20 and say so. Omit the Comments or Branch section when it's empty. Don't add other instructions; the repo's CLAUDE.md or AGENTS.md covers conventions.
4. **Start the agent:**
   ```sh
   linear-kickoff start --issue <ID> --agent <agent> --dir <repo> --prompt-file "$TMPDIR/kickoff-<ID>.md" [--focus] [--force]
   ```
   Exit 4 means a tab for the issue is already open. Tell the user and skip the issue unless they asked for `--force`.
5. **Mark it started.** If the issue's state type is `triage`, `backlog` or `unstarted`, move it to the team's first `started` state (usually "In Progress") with `save_issue`. Don't add a comment.

## Report

One line per issue, for example:

```
JAS-12 → codex in ~/Repos/shell-tools (Rex tab "JAS-12 codex"), moved to In Progress
JAS-14 already running in "JAS-14 claude", skipped
```

If anything failed, give the error in one line and stop. Don't retry by other means.
