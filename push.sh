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
# One row memo for the project: a row that passed on the same inputs in any tree (the tip's own push included)
# does not run again; a pass holds while every limit row it measured stays at or above its measured count.
MEMO=/mnt/project-files/handoff/rewrite/row-memo
[ -d /mnt/project-files ] || MEMO="${TMPDIR:-/tmp}/quench-row-memo"
mkdir -p "$MEMO" target
[ "$(readlink target/qx-row-memo)" = "$MEMO" ] || { rm -rf target/qx-row-memo; ln -s "$MEMO" target/qx-row-memo; }
# A worktree's tests/lua54, test262, tz, cldr and ucd are symlinks (type changes): they never count as changes.
[ -z "$(git status --porcelain --untracked-files=no | grep -v '^ T ')" ] || { echo "push: uncommitted changes"; git status --short --untracked-files=no | grep -v '^ T '; exit 1; }

merge_tip() {
  git fetch -q origin "$B"
  TESTED=$(git rev-parse "origin/$B")
  if ! git merge -q --no-edit "$TESTED"; then
    # Two pushes that both lowered limits meet in the one-line limits file: each row takes the lower count.
    if [ "$(git diff --name-only --diff-filter=U)" = "${WRITTEN[0]}" ]; then
      awk 'NR==FNR { v[$1]=$2; o[++n]=$1; next } { if (!($1 in v)) o[++n]=$1; if (!($1 in v) || $2+0 < v[$1]+0) v[$1]=$2 }
           END { printf "("; for (i=1;i<=n;i++) printf "%s(%s %s)", (i>1?" ":""), o[i], v[o[i]]; print ")" }' \
        <(git show ":3:${WRITTEN[0]}" | rows) <(git show ":2:${WRITTEN[0]}" | rows) > "${WRITTEN[0]}"
      git add "${WRITTEN[0]}" && git commit -q --no-edit && return 0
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
  # This tree passed the whole push check; commits that landed meanwhile passed theirs (user 12-24 00:19:
  # "if a few commits landed, and you passed checks - push!"). A clean join is pushed once it builds and
  # types (qx show zero); a join with conflicts stops above. After the push, run the full check on the new tip:
  # a row the join made red is repaired by its owner at once.
  echo "push: the tip moved; the joined tree must build and type"
  ( joined ) || { stop_renewing; not_green "push: the joined tree does not build or type"; }
  stop_renewing; BASE=$TESTED; green
}
joined() {
  cargo build --release --quiet
  ./target/release/qx show zero 2>&1 | tail -9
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
# The holder keeps its turn as long as each joined tree builds and types: a tip moved by a push from outside
# the queue costs a build and qx show zero, never the turn.
while :; do
  catch_up
  git push -q origin "HEAD:$B" 2>/dev/null && { rm -f "$GREEN"; echo "push: done $(git rev-parse --short HEAD)"; exit 0; }
  alive_until 300
done
