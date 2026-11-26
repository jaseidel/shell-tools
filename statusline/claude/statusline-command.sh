#!/bin/bash
# Claude Code statusLine mimicking Codex CLI status line.
input=$(cat)

# One jq call, tab-free: emit fields on separate lines via unit separator.
IFS=$'\x1f' read -r cwd projdir sbx model effort fast pmode five week ctxsize remain cost < <(
  printf '%s' "$input" | jq -r '[
    (.workspace.current_dir // .cwd // ""),
    (.workspace.project_dir // ""),
    (.sandbox.enabled // .sandbox_enabled // "" | tostring),
    (.model.display_name // ""),
    (.effort.level // ""),
    (if .fast_mode == true then "1" else "" end),
    (.permission_mode // .permissionMode // ""),
    (.rate_limits.five_hour.used_percentage // "" | if type=="number" then (100-.|floor|tostring) else "" end),
    (.rate_limits.seven_day.used_percentage // "" | if type=="number" then (100-.|floor|tostring) else "" end),
    (.context_window.context_window_size // "" | tostring),
    (.context_window.remaining_percentage // "" | if type=="number" then (.|floor|tostring) else "" end),
    (.cost.total_cost_usd // "" | if type=="number" then (.*100|round/100|tostring) else "" end)
  ] | join("\u001f")' 2>/dev/null
)

C() { printf '\033[%sm%s\033[0m' "$1" "$2"; }
parts=()
add() { [ -n "$2" ] && parts+=("$(C "$1" "$2")"); }

# hostname
add 90 "$(hostname -s 2>/dev/null)"

# current-dir (~ shortened)
[ -z "$cwd" ] && cwd=$PWD
short="${cwd/#$HOME/~}"
add 36 "$short"

# git-branch + git-status (same format/colors as starship.toml)
if [ -n "$cwd" ] && [ -d "$cwd" ]; then
  gi=$(git --no-optional-locks -C "$cwd" status --porcelain=v2 --branch --show-stash 2>/dev/null | awk '
    /^# branch\.oid /  { oid=$3 }
    /^# branch\.head / { head=$3 }
    /^# branch\.ab /   { ahead=substr($3,2)+0; behind=substr($4,2)+0 }
    /^# stash /        { stash=1 }
    /^u /              { conflicted++ }
    /^\? /             { untracked++ }
    /^[12] /           {
      x=substr($2,1,1); y=substr($2,2,1)
      if (x=="R" || y=="R") renamed++
      if (x=="D" || y=="D") deleted++
      if (y=="M" || y=="T") modified++
      if (x=="M" || x=="A" || x=="C" || x=="T") staged++
    }
    END {
      if (head=="") exit
      if (head=="(detached)") head=(oid!="" && oid!="(initial)") ? substr(oid,1,7) : "detached"
      printf "%s\037%d\037%d\037%d\037%d\037%d\037%d\037%d\037%d\037%d", head, ahead+0, behind+0, conflicted+0, stash+0, deleted+0, renamed+0, modified+0, staged+0, untracked+0
    }')
  if [ -n "$gi" ]; then
    IFS=$'\x1f' read -r branch ahead behind conflicted stash deleted renamed modified staged untracked <<< "$gi"
    T() { printf '\033[%sm%s\033[0m' "$1" "$2"; }
    parts+=("$(T '1;38;2;187;154;247' $'\xee\x82\xa0 '"$branch")")   # bold #bb9af7
    yel='1;38;2;224;175;104'                          # bold #e0af68
    s=""
    [ "$conflicted" -gt 0 ] && s+="=$conflicted"
    [ "$stash" -gt 0 ] && s+="≡"
    [ "$deleted" -gt 0 ] && s+="✘$deleted"
    [ "$renamed" -gt 0 ] && s+="»$renamed"
    [ "$modified" -gt 0 ] && s+="$(printf '\033[%sm!%s' "$yel" "$modified")"
    [ "$staged" -gt 0 ] && s+="$(printf '\033[0m\033[32m+%s\033[0m\033[%sm' "$staged" "$yel")"
    [ "$untracked" -gt 0 ] && s+="$(printf '\033[0m\033[38;2;247;118;142m?%s\033[0m\033[%sm' "$untracked" "$yel")"
    if [ "$ahead" -gt 0 ] && [ "$behind" -gt 0 ]; then s+="⇕⇡${ahead}⇣${behind}"
    elif [ "$ahead" -gt 0 ]; then s+="⇡${ahead}"
    elif [ "$behind" -gt 0 ]; then s+="⇣${behind}"
    fi
    [ -n "$s" ] && parts+=("$(printf '\033[%sm[%s]\033[0m' "$yel" "$s")")
  fi
fi

# sandbox (only shown when enabled). Use the status line input if it reports
# it; otherwise take sandbox.enabled from the highest-precedence settings file
# that sets it: managed > project local > project > user.
if [ -z "$sbx" ]; then
  pd=${projdir:-$cwd}
  for f in "/Library/Application Support/ClaudeCode/managed-settings.json" \
           "$pd/.claude/settings.local.json" "$pd/.claude/settings.json" \
           "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json"; do
    [ -f "$f" ] || continue
    v=$(jq -r 'if .sandbox.enabled == null then "" else (.sandbox.enabled|tostring) end' "$f" 2>/dev/null)
    [ -n "$v" ] && { sbx=$v; break; }
  done
fi
[ "$sbx" = "true" ] && add '1;38;2;158;206;106' "sandbox"   # bold #9ece6a

# model-with-reasoning
if [ -n "$model" ]; then
  m="$model"; [ -n "$effort" ] && m="$m $effort"
  add 34 "$m"
fi

# fast mode (only shown when enabled)
[ -n "$fast" ] && add '38;2;255;120;20' "↯ fast"

# permissions / approval-mode (only if exposed)
add 33 "$pmode"

# weekly / five-hour limit (percent left)
[ -n "$week" ] && add 33 "weekly ${week}%"
[ -n "$five" ] && add 33 "5h ${five}%"

# context window size / remaining
if [ -n "$ctxsize" ] && [ "$ctxsize" -gt 0 ] 2>/dev/null; then
  if [ "$ctxsize" -ge 1000000 ]; then sz="$((ctxsize/1000000))M"; else sz="$((ctxsize/1000))K"; fi
  add 90 "ctx $sz"
fi
if [ -n "$remain" ]; then
  col=32; [ "$remain" -lt 50 ] && col=33; [ "$remain" -lt 20 ] && col=31
  add $col "${remain}% left"
fi

# estimated-thread-cost
[ -n "$cost" ] && add 32 "\$$cost"

sep=$(C 90 ' · ')
out=""
for p in "${parts[@]}"; do
  if [ -z "$out" ]; then out="$p"; else out="$out$sep$p"; fi
done
printf '%s' "$out"
