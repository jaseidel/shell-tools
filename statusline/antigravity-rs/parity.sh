#!/bin/bash
# Compare the Rust Antigravity status line against the bash reference script byte for byte.
# Usage: statusline/antigravity-rs/parity.sh [path-to-binary]
set -u
here=$(cd "$(dirname "$0")" && pwd)
ref="$here/../antigravity/agy-statusline"
bin="${1:-$here/target/release/agy-statusline}"
[ -x "$bin" ] || { echo "missing binary: $bin (run cargo build --release)"; exit 2; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
g() { git -C "$1" -c user.name=t -c user.email=t@t -c commit.gpgsign=false "${@:2}" >/dev/null 2>&1; }

# Repos covering all git status symbols.
mk() { mkdir -p "$tmp/$1" && git init -q -b main "$tmp/$1"; }
mk clean; echo a > "$tmp/clean/a"; g "$tmp/clean" add a; g "$tmp/clean" commit -m 1
mk dirty; for f in a b c d e; do echo "$f" > "$tmp/dirty/$f"; done
          g "$tmp/dirty" add .; g "$tmp/dirty" commit -m 1
          echo x >> "$tmp/dirty/a"                       # modified
          echo y >> "$tmp/dirty/b"; g "$tmp/dirty" add b  # staged
          rm "$tmp/dirty/c"                               # deleted
          g "$tmp/dirty" mv d d2                          # renamed
          echo n > "$tmp/dirty/new"                       # untracked
          echo s >> "$tmp/dirty/e"; g "$tmp/dirty" stash push e  # stash
mk empty
mk detached; echo a > "$tmp/detached/a"; g "$tmp/detached" add a; g "$tmp/detached" commit -m 1
             g "$tmp/detached" checkout --detach

# Diverged repo (ahead 2, behind 1)
git init -q --bare -b main "$tmp/remote.git"
git clone -q "$tmp/remote.git" "$tmp/diverged" 2>/dev/null
echo a > "$tmp/diverged/a"; g "$tmp/diverged" add a; g "$tmp/diverged" commit -m 1; g "$tmp/diverged" push -u origin main
git clone -q "$tmp/remote.git" "$tmp/other" 2>/dev/null
echo r > "$tmp/other/r"; g "$tmp/other" add r; g "$tmp/other" commit -m r1; g "$tmp/other" push
g "$tmp/diverged" fetch origin
echo l1 > "$tmp/diverged/l1"; g "$tmp/diverged" add l1; g "$tmp/diverged" commit -m l1
echo l2 > "$tmp/diverged/l2"; g "$tmp/diverged" add l2; g "$tmp/diverged" commit -m l2

mkdir -p "$tmp/plain"

full() { # $1 = dir, $2 = extra JSON merged in
  local extra='{}'; [ $# -ge 2 ] && extra=$2
  jq -cn --arg d "$1" --argjson x "$extra" '{
    workspace:{current_dir:$d, project_dir:$d},
    model:{id:"gemini-4-carbon", display_name:"Gemini 4 Carbon", effort:"medium"},
    cycle_mode:"accept-edits",
    quota:{
      "gemini-weekly":{remaining_fraction:0.653, reset_in_seconds:353936},
      "gemini-5h":{remaining_fraction:0.829, reset_in_seconds:1615}
    },
    context_window:{context_window_size:1048576, remaining_percentage:85.8},
    cost:{total_usd:1.234}
  } * $x'
}

cases=(
  "full-clean|$(full "$tmp/clean")"
  "full-dirty|$(full "$tmp/dirty")"
  "diverged|$(full "$tmp/diverged")"
  "empty-repo|$(full "$tmp/empty")"
  "detached|$(full "$tmp/detached")"
  "non-git|$(full "$tmp/plain")"
  "vcs-fallback|$(full "$tmp/plain" '{"vcs":{"branch":"feat/virtual","dirty":true}}')"
  "missing-dir|$(full "$tmp/nope")"
  "home-dir|$(full "$HOME")"
  "sandbox-obj|$(full "$tmp/clean" '{"sandbox":{"enabled":true}}')"
  "sandbox-bool|$(full "$tmp/clean" '{"sandbox":true}')"
  "approval-lowctx|$(full "$tmp/clean" '{"tool_confirmation_pending":true,"context_window":{"context_window_size":200000,"remaining_percentage":15.7},"cost":{"total_usd":0.07}}')"
  "midctx-usedpct|$(full "$tmp/clean" '{"context_window":{"remaining_percentage":null,"used_percentage":57.2},"cost":{"total_usd":2}}')"
  "tier-quota|$(full "$tmp/clean" '{"model":{"id":"gemini-4-neon","display_name":"Gemini 4 Neon","effort":"high"},"quota":{"gemini-carbon-5h":{"remaining_fraction":0.10,"reset_in_seconds":3600},"gemini-neon-5h":{"remaining_fraction":0.77,"reset_in_seconds":3600}}}')"
  "other-quota|{\"cwd\":\"$tmp/plain\",\"quota\":{\"credits\":{\"remaining_fraction\":0.44,\"reset_in_seconds\":50000}}}"
  "effort-dedup|{\"cwd\":\"$tmp/plain\",\"model\":{\"display_name\":\"Gemini 4 Carbon (Medium)\",\"effort\":\"medium\"}}"
  "minimal|{}"
  "invalid|not json"
)

# Byte-identical checks run unwrapped: the bash script never wraps.
unset COLUMNS
fail=0
for c in "${cases[@]}"; do
  name=${c%%|*}; json=${c#*|}
  a=$(cd "$tmp/plain" && printf '%s' "$json" | bash "$ref"; echo .)
  b=$(cd "$tmp/plain" && printf '%s' "$json" | "$bin"; echo .)
  if [ "$a" == "$b" ]; then echo "ok    $name"
  else
    fail=1; echo "FAIL  $name"
    printf '  bash: %q\n  rust: %q\n' "$a" "$b"
  fi
done

# Wrapping (Rust only): both JSON terminal_width=90 and COLUMNS=90 must pack
# rows within 90-4=86 columns and rejoin cleanly to the unwrapped line.
wjson=$(full "$tmp/dirty")
one=$(cd "$tmp/plain" && printf '%s' "$wjson" | "$bin")
wjson_tw=$(full "$tmp/dirty" '{"terminal_width":90}')
wrapped_tw=$(cd "$tmp/plain" && printf '%s' "$wjson_tw" | "$bin")
wrapped_env=$(cd "$tmp/plain" && printf '%s' "$wjson" | COLUMNS=90 "$bin")
rows=$(printf '%s\n' "$wrapped_tw" | wc -l | tr -d ' ')
widest=$(printf '%s\n' "$wrapped_tw" | perl -CS -ne 's/\e\[[0-9;]*m//g; chomp; $m = length if length > $m; END { print $m + 0 }')
rejoined=$(printf '%s' "$wrapped_tw" | perl -pe 's/\n/\e[90m · \e[0m/g')
if [ "$rows" -gt 1 ] && [ "$widest" -le 86 ] && [ "$rejoined" == "$one" ] && [ "$wrapped_tw" == "$wrapped_env" ]; then
  echo "ok    wrap-90 ($rows rows, widest $widest)"
else
  fail=1; echo "FAIL  wrap-90 ($rows rows, widest $widest)"
fi

[ -n "${SHOW:-}" ] && for d in dirty diverged detached; do printf "%s\n" "$(full "$tmp/$d" | "$bin")"; done
exit $fail
