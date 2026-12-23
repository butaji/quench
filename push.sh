#!/usr/bin/env bash
# The one way to push to v2-experimental: bash push.sh, in your worktree, everything committed (see CLAUDE.md).
# It merges the tip, runs the push check on the merged tree and pushes only on "check: PASS".
set -euo pipefail
B=v2-experimental
CHECK=(./target/release/qx check all lua54 laws heap lua-heap test262 --list tests/push-262.txt)
# Files the check itself writes back. The limits file only ever goes down (a row writes a lower count it measured):
# after a green check its lowered rows are committed and go out with this push; otherwise both are restored.
WRITTEN=(qc/qx/quench-limits.qc tests/push-262.txt)

cd "$(git rev-parse --show-toplevel)"
# A worktree's tests/lua54, test262, tz, cldr and ucd are symlinks (type changes): they never count as changes.
[ -z "$(git status --porcelain --untracked-files=no | grep -v '^ T ')" ] || { echo "push: uncommitted changes"; git status --short --untracked-files=no | grep -v '^ T '; exit 1; }

in_conflict() { git diff --name-only --diff-filter=U | grep -qxF "$1"; }
# The limits file: each row takes the lower count.
merge_limits() {
  in_conflict "${WRITTEN[0]}" || return 0
  awk 'NR==FNR { v[$1]=$2; o[++n]=$1; next } { if (!($1 in v)) o[++n]=$1; if (!($1 in v) || $2+0 < v[$1]+0) v[$1]=$2 }
       END { printf "("; for (i=1;i<=n;i++) printf "%s(%s %s)", (i>1?" ":""), o[i], v[o[i]]; print ")" }' \
    <(git show ":3:${WRITTEN[0]}" | rows) <(git show ":2:${WRITTEN[0]}" | rows) > "${WRITTEN[0]}"
}
# The type file is a set of forms: a form that one side deleted goes, one that a side added stays.
# A name that got a different new form on each side is a real conflict.
SHAPES=qc/shapes.qc
forms() { git show ":$1:$SHAPES" | sed 's/^(/\x02(/; s/ (\(type\|takes\|gives\|sig\|changes\|fills\) /\n\x01(\1 /g'; }
merge_shapes() {
  in_conflict "$SHAPES" || return 0
  local d; d=$(mktemp -d)
  forms 2 > "$d/ours"; forms 1 > "$d/base"; forms 3 > "$d/theirs"
  { git merge-file -p --union "$d/ours" "$d/base" "$d/theirs"; } > "$d/both"
  awk '{ f=substr($0,2) } FILENAME==ARGV[1] { b[f]; next } FILENAME==ARGV[2] { o[f]; next } FILENAME==ARGV[3] { t[f]; next }
       !/^[\x01\x02]/ { print; next } (f in b) && !((f in o) && (f in t)) { next } seen[f]++ { next }
       !(f in b) && (f in o) != (f in t) { split(f,w," "); k=w[1]" "w[2]; side=(f in o) ? 1 : 2; if (from[k]+0 == 3-side) { print "push: changed on both sides: " k > "/dev/stderr"; bad=1 } from[k]=side }
       { print }
       END { exit bad }' "$d/base" "$d/ours" "$d/theirs" "$d/both" > "$d/merged" || return 1
  sed -z 's/\n\x01(/ (/g; s/\x02(/(/g' "$d/merged" > "$SHAPES"
}

merge_tip() {
  git fetch -q origin "$B"
  TESTED=$(git rev-parse "origin/$B")
  if ! git merge -q --no-edit "$TESTED"; then
    # Two files take edits from every push on few long lines, so their conflicts are settled entry by entry.
    if [ -z "$(git diff --name-only --diff-filter=U | grep -vxF -e "${WRITTEN[0]}" -e "$SHAPES")" ] && merge_limits && merge_shapes; then
      git add "${WRITTEN[0]}" "$SHAPES" && git commit -q --no-edit && return 0
    fi
    git merge --abort || true
    rm -f "${GREEN:-/nonexistent}"; echo "push: merge conflict, nothing pushed"; exit 1
  fi
}

check() {
  local t0; t0=$(date +%s)
  cargo build --release --quiet
  local log; log=$(mktemp)
  local ok=1
  "${CHECK[@]}" 2>&1 | tee "$log" || ok=0
  git checkout -q -- "${WRITTEN[1]}"
  [ "$ok" = 1 ] && [ "$(grep '^check: ' "$log" | tail -1)" = "check: PASS" ] || { git checkout -q -- "${WRITTEN[@]}"; echo "push: the check did not pass, nothing pushed"; exit 1; }
  echo "push: the check passed in $(( $(date +%s) - t0 )) s"
  keep_limits
}

# Commit the limits this green check lowered on this tree; a limit that rose is refused by limits_shrink.
keep_limits() {
  git diff --quiet -- "${WRITTEN[0]}" && return 0
  local raised
  raised=$(awk 'NR==FNR { was[$1]=$2; next } ($1 in was) && $2+0 > was[$1]+0 { print $1 }' \
    <(git show "HEAD:${WRITTEN[0]}" | rows) <(rows < "${WRITTEN[0]}"))
  [ -z "$raised" ] || { git checkout -q -- "${WRITTEN[0]}"; echo "push: the check raised a limit ($raised), nothing pushed"; exit 1; }
  echo "push: limits measured lower on this tree:"; git diff -U0 -- "${WRITTEN[0]}" | grep '^[-+](' | rows | sort | uniq -u | head -20 || true
  git commit -q -m "Limits measured on the merged tree" -- "${WRITTEN[0]}"
}

# Limits only shrink: no row of the merged tree may stand above the same row on the tip.
rows() { grep -o '([a-z0-9-]* [0-9][0-9]*)' | tr -d '()'; }
limits_shrink() {
  local raised
  raised=$(awk 'NR==FNR { tip[$1]=$2; next } ($1 in tip) && $2+0 > tip[$1]+0 { print $1 " " tip[$1] " -> " $2 }' \
    <(git show "$TESTED:${WRITTEN[0]}" | rows) <(rows < "${WRITTEN[0]}"))
  [ -z "$raised" ] || { echo "push: a limit rose against the tip, nothing pushed"; echo "$raised"; exit 1; }
}

# The push lock: after a green full check, threads push one at a time, oldest ticket first.
# A ticket is a file in QUEUE holding the second (epoch) until which its owner is alive; its owner renews it
# every few seconds for 5 minutes ahead, so a dead process drops out of the queue on its own.
# While it waits, a pusher merges each new tip and checks it (catch_up), so the holder only checks
# what landed in the last moments. GREEN (in this worktree's git dir) keeps the checked tree, its base and
# the ticket: push.sh started again on that tree (e.g. after a cut-off wait) skips the check and keeps its place.
# Sessions of the project share the queue in its project folder; elsewhere the queue is this machine's own.
QUEUE=/mnt/project-files/handoff/rewrite/push-queue
[ -d /mnt/project-files ] || QUEUE="${TMPDIR:-/tmp}/quench-push-queue"
GREEN="$(git rev-parse --absolute-git-dir)/push-green"
TICKET=""; BASE=""; RENEW=""
alive_until() { [ -z "$TICKET" ] || echo $(( $(date +%s) + $1 )) > "$TICKET"; }
renewing() { alive_until 300; ( while sleep 20; do alive_until 300; done ) & RENEW=$!; }
stop_renewing() { [ -z "$RENEW" ] || kill "$RENEW" 2>/dev/null || true; RENEW=""; }
free_lock() { stop_renewing; [ -z "$TICKET" ] || rm -f "$TICKET"; TICKET=""; }
green() { echo "$(git rev-parse HEAD) $BASE $TICKET" > "$GREEN"; }
not_green() { rm -f "$GREEN"; echo "$1, nothing pushed"; exit 1; }
# Merge the tip and, when it moved, run the push check on the merged tree; the ticket stays renewed meanwhile.
catch_up() {
  local before=$TESTED
  merge_tip
  [ "$before" != "$TESTED" ] || return 0
  limits_shrink
  renewing
  # The check picks its rows from the files of each row's programs that differ from the tip; the tip passed
  # its own rows, so this covers every row whose inputs the merge changed, ours and theirs together.
  echo "push: the tip moved; checking the merged tree"
  ( check ) || { stop_renewing; not_green "push: the check failed on the merged tree"; }
  stop_renewing; BASE=$TESTED; green
}
first_ticket() {
  local now; now=$(date +%s)
  for t in $(ls "$QUEUE" | sort); do
    [ "$(cat "$QUEUE/$t" 2>/dev/null || echo 0)" -ge "$now" ] 2>/dev/null || { rm -f "$QUEUE/$t"; continue; }
    echo "$QUEUE/$t"; return
  done
}

if [ -f "$GREEN" ] && [ "$(cut -d' ' -f1 "$GREEN")" = "$(git rev-parse HEAD)" ]; then
  BASE=$(cut -d' ' -f2 "$GREEN"); TICKET=$(cut -d' ' -f3 "$GREEN"); TESTED=$BASE
  echo "push: this tree passed already; back in the queue"
else
  rm -f "$GREEN"
  merge_tip
  limits_shrink
  check
  BASE=$TESTED
fi
mkdir -p "$QUEUE"
[ -n "$TICKET" ] && [ -f "$TICKET" ] || TICKET="$QUEUE/$(date +%s%N).$(hostname).$$"
alive_until 300; green
# A failed waiter leaves the queue at once; a cut-off one (still green) keeps its place.
trap 'stop_renewing; [ -f "$GREEN" ] || rm -f "$TICKET"' EXIT
said=""
while [ "$(first_ticket)" != "$TICKET" ]; do
  [ -n "$said" ] || { echo "push: waiting in the queue; if this is cut off, start push.sh again on this tree: it keeps its place"; said=1; }
  catch_up
  alive_until 300; sleep 5
done
trap free_lock EXIT
for try in 1 2 3 4 5; do
  catch_up
  git push -q origin "HEAD:$B" 2>/dev/null && { rm -f "$GREEN"; echo "push: done $(git rev-parse --short HEAD)"; exit 0; }
done
not_green "push: the tip moved five times while we held the queue"
