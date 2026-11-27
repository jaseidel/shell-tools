#!/bin/bash
# Compare the Rust status line against the bash reference script byte for byte.
# Usage: statusline/claude-rs/parity.sh [path-to-binary]
set -u
here=$(cd "$(dirname "$0")" && pwd)
ref="$here/../claude/statusline-command.sh"
bin="${1:-$here/target/release/claude-statusline}"
[ -x "$bin" ] || { echo "missing binary: $bin (run cargo build --release)"; exit 2; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
g() { git -C "$1" -c user.name=t -c user.email=t@t -c commit.gpgsign=false "${@:2}" >/dev/null 2>&1; }

# Repos covering the git status segment.
mk() { mkdir -p "$tmp/$1" && git init -q -b main "$tmp/$1"; }
mk clean;  echo a > "$tmp/clean/a"; g "$tmp/clean" add a; g "$tmp/clean" commit -m 1
mk dirty;  for f in a b c d e; do echo $f > "$tmp/dirty/$f"; done
           g "$tmp/dirty" add .; g "$tmp/dirty" commit -m 1
           echo x >> "$tmp/dirty/a"                      # modified
           echo y >> "$tmp/dirty/b"; g "$tmp/dirty" add b # staged
           rm "$tmp/dirty/c"                              # deleted
           g "$tmp/dirty" mv d d2                          # renamed
           echo n > "$tmp/dirty/new"                      # untracked
           echo s >> "$tmp/dirty/e"; g "$tmp/dirty" stash push e  # stash
mk empty
mk detached; echo a > "$tmp/detached/a"; g "$tmp/detached" add a; g "$tmp/detached" commit -m 1
             g "$tmp/detached" checkout --detach
git clone -q "$tmp/clean" "$tmp/ahead" 2>/dev/null
echo b > "$tmp/ahead/b"; g "$tmp/ahead" add b; g "$tmp/ahead" commit -m 2
mkdir -p "$tmp/plain" "$tmp/sbx/.claude"
echo '{"sandbox":{"enabled":true}}' > "$tmp/sbx/.claude/settings.json"

full() { # $1 = dir, $2 = extra JSON merged in
  local extra='{}'; [ $# -ge 2 ] && extra=$2
  jq -cn --arg d "$1" --argjson x "$extra" '{
    workspace:{current_dir:$d, project_dir:$d}, model:{display_name:"Opus 5.5"},
    effort:{level:"high"}, permission_mode:"plan",
    rate_limits:{five_hour:{used_percentage:12.3}, seven_day:{used_percentage:40}},
    context_window:{context_window_size:1000000, remaining_percentage:88.2},
    cost:{total_cost_usd:1.234}} * $x'
}

cases=(
  "full-clean|$(full "$tmp/clean")"
  "full-dirty|$(full "$tmp/dirty")"
  "empty-repo|$(full "$tmp/empty")"
  "detached|$(full "$tmp/detached")"
  "ahead|$(full "$tmp/ahead")"
  "non-git|$(full "$tmp/plain")"
  "missing-dir|$(full "$tmp/nope")"
  "home-dir|$(full "$HOME")"
  "fast-lowctx|$(full "$tmp/clean" '{"fast_mode":true,"context_window":{"context_window_size":200000,"remaining_percentage":15.7},"cost":{"total_cost_usd":0.07}}')"
  "midctx-cost2|$(full "$tmp/clean" '{"context_window":{"remaining_percentage":42},"cost":{"total_cost_usd":2}}')"
  "sandbox-input|$(full "$tmp/plain" '{"sandbox":{"enabled":true}}')"
  "sandbox-settings|$(full "$tmp/sbx")"
  "camel-pmode|{\"cwd\":\"$tmp/clean\",\"permissionMode\":\"acceptEdits\"}"
  "model-no-effort|{\"cwd\":\"$tmp/plain\",\"model\":{\"display_name\":\"Sonnet\"}}"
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
# Wrapping (Rust only): with COLUMNS=100 every row must fit in 100-4 columns,
# and joining the rows back with the separator must give the unwrapped line.
wjson=$(full "$tmp/dirty")
one=$(cd "$tmp/plain" && printf '%s' "$wjson" | "$bin")
wrapped=$(cd "$tmp/plain" && printf '%s' "$wjson" | COLUMNS=100 "$bin")
rows=$(printf '%s\n' "$wrapped" | wc -l | tr -d ' ')
widest=$(printf '%s\n' "$wrapped" | perl -CS -ne 's/\e\[[0-9;]*m//g; chomp; $m = length if length > $m; END { print $m + 0 }')
rejoined=$(printf '%s' "$wrapped" | perl -pe 's/\n/\e[90m · \e[0m/g')
if [ "$rows" -gt 1 ] && [ "$widest" -le 96 ] && [ "$rejoined" == "$one" ]; then echo "ok    wrap-100 ($rows rows, widest $widest)"
else fail=1; echo "FAIL  wrap-100 ($rows rows, widest $widest)"; fi

[ -n "${SHOW:-}" ] && for d in dirty ahead detached sbx; do printf "%s\n" "$(printf "{\"cwd\":\"%s\"}" "$tmp/$d" | "$bin")"; done
exit $fail
