// OpenCode TUI plugin that replaces the footer row under the prompt with the
// output of `opencode-statusline` (statusline/opencode-rs), so OpenCode shows
// the same status line as the Claude Code, Codex, and Antigravity setups.
//
// The plugin collects what only OpenCode knows (directory, model, variant,
// context usage, cost, footer width) into a JSON payload, pipes it to the
// command, and turns the ANSI SGR output back into styled OpenTUI spans.
// The command adds hostname and Git status itself.
//
// Options (cli.json → plugins[].options):
//   command   path to the status line binary (default: opencode-statusline on
//             PATH, then ~/.cargo/bin/opencode-statusline)
//   interval  milliseconds between refreshes that pick up Git changes (5000)

import { Plugin } from "@opencode/plugin/tui"
import { RGBA } from "@opentui/core"
import { createEffect, createMemo, createSignal, For, on, onCleanup, Show, untrack } from "solid-js"

type Span = { text: string; fg?: RGBA; bold: boolean }

const SPINNER = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
const TIMEOUT_MS = 2000

/** Split ANSI output into rows of styled spans. Handles the SGR codes the
 * status line emits: reset, bold, 16-color, 256-color, and truecolor fg. */
export function parseAnsi(out: string): Span[][] {
  return out.split("\n").map((line) => {
    const spans: Span[] = []
    let fg: RGBA | undefined
    let bold = false
    const re = /\x1b\[([0-9;]*)m/g
    let last = 0
    const push = (text: string) => {
      if (text) spans.push({ text, fg, bold })
    }
    for (let m = re.exec(line); m; m = re.exec(line)) {
      push(line.slice(last, m.index))
      last = re.lastIndex
      const codes = m[1] === "" ? [0] : m[1].split(";").map(Number)
      for (let i = 0; i < codes.length; i++) {
        const c = codes[i]
        if (c === 0) [fg, bold] = [undefined, false]
        else if (c === 1) bold = true
        else if (c === 22) bold = false
        else if (c === 39) fg = undefined
        else if (c >= 30 && c <= 37) fg = RGBA.fromIndex(c - 30)
        else if (c >= 90 && c <= 97) fg = RGBA.fromIndex(c - 90 + 8)
        else if (c === 38 && codes[i + 1] === 5) {
          fg = RGBA.fromIndex(codes[i + 2] ?? 7)
          i += 2
        } else if (c === 38 && codes[i + 1] === 2) {
          fg = RGBA.fromInts(codes[i + 2] ?? 0, codes[i + 3] ?? 0, codes[i + 4] ?? 0)
          i += 4
        }
      }
    }
    push(line.slice(last))
    return spans
  })
}

function resolveCommand(option: unknown): string {
  const home = process.env.HOME ?? ""
  if (typeof option === "string" && option) return option.replace(/^~(?=\/|$)/, home)
  return Bun.which("opencode-statusline") ?? `${home}/.cargo/bin/opencode-statusline`
}

async function runCommand(command: string, payload: string, cwd: string | undefined): Promise<string> {
  const proc = Bun.spawn([command], {
    cwd,
    stdin: new Blob([payload]),
    stdout: "pipe",
    stderr: "ignore",
  })
  const timer = setTimeout(() => proc.kill(), TIMEOUT_MS)
  try {
    const out = await new Response(proc.stdout).text()
    await proc.exited
    return out.replace(/\n+$/, "")
  } finally {
    clearTimeout(timer)
  }
}

/** Percentage of the context window left after the latest assistant turn,
 * using the same message selection and token sum as OpenCode's own footer. */
function contextRemaining(ctx: any, sessionID: string): number | undefined {
  const session = ctx.data.session.get(sessionID)
  if (!session) return
  const messages: any[] = ctx.data.session.message.list(sessionID) ?? []
  const revert = session.revert?.messageID
  const end = revert ? messages.findIndex((m) => m.id === revert) : messages.length
  if (end === -1) return
  const compacted = messages.findLastIndex((m, i) => m.type === "compaction" && m.status === "completed" && i < end)
  const last = messages.findLast((m, i) => m.type === "assistant" && m.tokens !== undefined && i > compacted && i < end)
  if (!last) return
  const t = last.tokens
  const used = t.input + t.output + t.reasoning + t.cache.read + t.cache.write
  if (used <= 0) return
  const model = ctx.data.location.model
    .list(session.location)
    ?.find((m: any) => m.providerID === last.model.providerID && m.id === last.model.id)
  const limit = model?.limit?.context
  return limit ? 100 - (used / limit) * 100 : undefined
}

function StatusLine(props: { ctx: any; sessionID?: string; mode: string }) {
  const ctx = props.ctx
  const command = resolveCommand(ctx.options.command)
  const interval = Number(ctx.options.interval) > 0 ? Number(ctx.options.interval) : 5000

  const [width, setWidth] = createSignal(0)
  const [rows, setRows] = createSignal<Span[][]>([])
  const [frame, setFrame] = createSignal(0)

  const location = createMemo(
    () =>
      (props.sessionID ? ctx.data.session.get(props.sessionID)?.location : undefined) ??
      ctx.location ??
      ctx.data.location.default(),
  )
  const running = createMemo(() => !!props.sessionID && ctx.data.session.status(props.sessionID) === "running")

  const payload = createMemo(() => {
    const loc = location()
    const selected = ctx.ui.model.current()
    const model = selected
      ? ctx.data.location.model
          .list(loc)
          ?.find((m: any) => m.providerID === selected.providerID && m.id === selected.modelID)
      : undefined
    const sid = props.sessionID
    const remaining = sid ? contextRemaining(ctx, sid) : undefined
    const cost = sid ? ctx.data.session.cost(sid) : undefined
    const w = width()
    return JSON.stringify({
      cwd: loc?.directory,
      model: selected ? { display_name: model?.name ?? selected.modelID, variant: selected.variant } : undefined,
      mode: props.mode,
      context_window: remaining === undefined ? undefined : { remaining_percentage: remaining },
      cost: cost ? { total_cost_usd: cost } : undefined,
      width: w > 0 ? Math.max(1, w - (running() ? 2 : 0)) : undefined,
    })
  })

  // One run at a time; a change that arrives mid-run triggers one more run.
  let busy = false
  let again = false
  let alive = true
  const refresh = async () => {
    if (busy) {
      again = true
      return
    }
    busy = true
    try {
      do {
        again = false
        const body = untrack(payload)
        const out = await runCommand(command, body, untrack(location)?.directory).catch(
          (e) => `\x1b[31mstatus line: ${e instanceof Error ? e.message : String(e)}\x1b[0m`,
        )
        if (alive) setRows(parseAnsi(out))
      } while (again && alive)
    } finally {
      busy = false
    }
  }

  createEffect(on(payload, () => void refresh()))
  const poll = setInterval(() => void refresh(), interval)
  const spin = setInterval(() => {
    if (untrack(running)) setFrame((f) => (f + 1) % SPINNER.length)
  }, 80)
  onCleanup(() => {
    alive = false
    clearInterval(poll)
    clearInterval(spin)
  })

  return (
    <box
      width="100%"
      minWidth={0}
      flexDirection="column"
      onSizeChange={function (this: { width: number }) {
        const w = this.width
        queueMicrotask(() => setWidth(w))
      }}
    >
      <For each={rows().length ? rows() : [[]]}>
        {(row, i) => (
          <text wrapMode="none">
            <Show when={i() === 0 && running()}>
              <span style={{ fg: ctx.theme.text.muted }}>{SPINNER[frame()] + " "}</span>
            </Show>
            <For each={row}>
              {(s) => (
                <span style={{ fg: s.fg ?? ctx.theme.text.base, bold: s.bold }}>
                  {s.text}
                </span>
              )}
            </For>
          </text>
        )}
      </For>
    </box>
  )
}

export default Plugin.define({
  id: "shell-tools.statusline",
  setup(ctx: any) {
    ctx.ui.slot({
      replace: "prompt.footer",
      render: (props: { sessionID?: string; mode: string }) => (
        <StatusLine ctx={ctx} sessionID={props.sessionID} mode={props.mode} />
      ),
    })
  },
})
