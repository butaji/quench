#!/usr/bin/env bash
# The one way to push to v2-experimental: bash push.sh, in your worktree, everything committed (see AGENTS.md).
# It merges the tip, runs the push check on the merged tree and pushes only after a "check: PASS".
# When commits land after that check, the joined tree is pushed once it builds and types, and the check then
# runs on the pushed tip.
set -euo pipefail
B=v2-experimental
CHECK=(./target/release/qx check all lua54 laws heap lua-heap wasm wast test262 --list tests/push-262.txt)
# Files the check itself writes back. The limits file only ever goes down (a row writes a lower count it measured):
# after a green check its lowered rows are committed and go out with this push; otherwise both are restored.
WRITTEN=(qc/qx/quench-limits.qc tests/push-262.txt)
rows() { grep -o '([^() ]* [0-9][0-9]*)' | tr -d '()'; }

cd "$(git rev-parse --show-toplevel)"
# One row memo for the project: a row that passed on the same inputs in any tree (the tip's own push included)
# does not run again; a pass holds while every limit row it measured stays at or above its measured count.
COMMON=${QUENCH_SHARED:-/mnt/project-files/handoff/rewrite}
OWN="${TMPDIR:-/tmp}/quench-shared"
[ -n "${QUENCH_SHARED:-}" ] || [ -d /mnt/project-files ] || COMMON=$OWN
mkdir -p target
shared() { mkdir -p "$1" "$(dirname "$2")"; [ "$(readlink "$2")" = "$1" ] || { rm -rf "$2"; ln -s "$1" "$2"; }; }
# The runs inside a row: what a program printed or how many instructions it took, by the contents of the program, its input, its limits and the runner.
# A row whose sources changed runs again, but a program that came out the same is not run again. Failures are never kept.
use_store() {
  SHARED=$1 OFFERS=$1/offers REPAIRS=$1/quench-repairs QUEUE=$1/push-queue HELD=$1/push-held AFTER_RED=$1/red-after-push.txt
  shared "$1/row-memo" target/qx-row-memo; shared "$1/kept-runs" target/qx-kept-runs; shared "$1/kept-counts" target/qx-keep/count
  mkdir -p "$REPAIRS" "$QUEUE" "$HELD"
}
# A common store that takes no files (a full folder) is left for one on this machine, which starts with what can be read of the common one: the
# red rows, the tickets and the passed rows at once, the kept runs while the check goes on. Pushes from two machines then no longer see
# each other's tickets, and git decides: it refuses a push that is not made on the newest tip, which is joined and tested again.
takes_files() {
  local ok=1 f="$1/.room.$(hostname).$$"
  { mkdir -p "$1" && echo room > "$f" && [ "$(cat "$f")" = room ] && ok=0; } 2>/dev/null || true
  rm -f "$f" 2>/dev/null || true; return $ok
}
room() { [ "$SHARED" = "$OWN" ] || takes_files "$SHARED" || own_store; }
own_store() {
  local d; echo "push: $SHARED takes no files; going on with $OWN"
  mkdir -p "$OWN"; rm -rf "$OWN/quench-repairs"
  for d in quench-repairs push-queue push-held red-after-push.txt row-memo; do [ ! -e "$SHARED/$d" ] || cp -rp "$SHARED/$d" "$OWN/" 2>/dev/null || true; done
  ( for d in kept-counts kept-runs; do [ ! -d "$SHARED/$d" ] || cp -rnp "$SHARED/$d" "$OWN/"; done ) > /dev/null 2>&1 &
  use_store "$OWN"
  [ -z "${TICKET:-}" ] || { TICKET=$QUEUE/$(basename "$TICKET"); alive_until 300; }
}
SHARED=$COMMON
if [ "${1:-}" = row ]; then OFFERS=$COMMON/offers; elif takes_files "$COMMON"; then use_store "$COMMON"; else own_store; fi
# Rows of one check on several machines. A push check offers its commit in OFFERS/COMMIT; "bash push.sh help", started by a
# thread in a worktree of its own container, claims a group of the rows below, fetches the commit, builds it and runs them.
# Only names from HELPED are ever run, so nothing in the shared folder says what to execute. Rows that count
# instructions or measure time or memory stay at home. A helper answers with a passed row only; a row that failed there, or whose
# helper falls silent, runs at home. A helper gives its rows back as soon as its container checks or measures something else.
HELPED=("tight front-laws printed-laws" "parser-p1-laws cache-laws class-laws")
SILENT=60 LONGEST=420
fresh() { local t; t=$(cat "$1" 2>/dev/null || true); [[ "$t" =~ ^[0-9]+$ ]] && [ $(( $(date +%s) - t )) -lt "$SILENT" ]; }
beating() { while kill -0 $$ 2>/dev/null && date +%s > "$1.new" && mv "$1.new" "$1"; do sleep 10; done; }
offer() {
  local at; at=$(git rev-parse HEAD); OFFER=$OFFERS/$at BEAT=""; rm -rf "$OFFER"; mkdir -p "$OFFER" || return 0
  git bundle create -q "$OFFER/tree" HEAD "^origin/$B" 2>/dev/null || rm -f "$OFFER/tree"
  ln -sfn "$OFFER" target/qx-away
  beating "$OFFER/offer" 2>/dev/null & BEAT=$!
}
withdraw() { kill "$BEAT" 2>/dev/null || true; rm -f target/qx-away; rm -rf "$OFFER"; }
# bash push.sh row QX ROW: a claimed row of the running check, answered by its helper or run here.
if [ "${1:-}" = row ]; then
  while [ ! -f "target/qx-away/$3.failed" ] && fresh "target/qx-away/$3.claim"; do
    [ ! -f "target/qx-away/$3.passed" ] || { cat "target/qx-away/$3.passed"; exit 0; }
    sleep 2
  done
  exec "$2" check "$3"
fi
# Whether this container runs a check or a measurement outside this helper's own session.
measuring() {
  local me; me=$(ps -o pgid= -p $$ 2>/dev/null || echo 0)
  { ps -eo pid=,ppid=,pgid=,args= 2>/dev/null || ps -eo pid=,ppid=,pgid=,comm=; } | awk -v me="$me" '$3 != me+0 && /qx (check|prof)|valgrind|push\.sh( |$)/ && !/push\.sh help/ && !/awk/ { found=1 } END { exit !found }'
}
claim() { local r; [ ! -e "$O/want" ] || return 1; for r in $1; do [ ! -e "$O/$r.claim" ] || return 1; done; for r in $1; do beating "$O/$r.claim" 2>/dev/null & BEATS="$BEATS $!"; done; }
give_back() { local r; kill $BEATS 2>/dev/null || true; for r in $1; do [ -f "$O/$r.passed" ] || [ ! -d "$O" ] || { rm -f "$O/$r.claim"; touch "$O/$r.failed"; }; done; }
help_row() {
  if ./target/release/qx check "$1" > "target/help-$1.log" 2>&1; then cp "target/help-$1.log" "$O/$1.new" && mv "$O/$1.new" "$O/$1.passed"; else touch "$O/$1.failed"; fi
}
tests_linked() {
  local s; for s in $(git config -f .gitmodules --get-regexp path | cut -d' ' -f2); do
    [ -n "$(ls -A "$s/" 2>/dev/null)" ] && continue
    rm "$s" 2>/dev/null || rmdir "$s" 2>/dev/null || true
    if [ -n "$(ls -A "$1/$s/" 2>/dev/null)" ]; then ln -sfn "$1/$s" "$s"; else git submodule update -q --init --depth 1 "$s" || true; fi
    [ -n "$(ls -A "$s/" 2>/dev/null)" ] || { echo "push: $s is empty: git submodule update --init --depth 1 $s"; return 1; }
  done
}
help_tree() {
  local at=$1 r; git fetch -q origin "$B"; [ ! -f "$O/tree" ] || git fetch -q "$O/tree" HEAD
  git checkout -q --force --detach "$at"; [ "$(git rev-parse HEAD)" = "$at" ] && tests_linked "$HERE" || return 1
  cargo build --release --quiet || return 1
  while [ ! -f "$O/want" ] && fresh "$O/offer"; do sleep 1; done
  for r in $2; do if grep -qx "$r" "$O/want"; then help_row "$r" & fi; done; wait
}
if [ "${1:-}" = help ]; then
  ! command -v setsid >/dev/null 2>&1 || [ "$(ps -o sid= -p $$)" -eq $$ ] || exec setsid -w bash "$0" help
  HERE=$PWD; T=$PWD/target/help; [ -e "$T/.git" ] || { git fetch -q origin "$B"; git worktree add -q --detach "$T" "origin/$B"; }
  cd "$T"; mkdir -p target "$OFFERS"
  tests_linked "$HERE" || exit 1
  echo "push: helping until this is stopped (process $$)"
  while sleep 3; do
    measuring && continue
    for O in "$OFFERS"/*; do
      at=$(basename "$O"); [[ "$at" =~ ^[0-9a-f]{40}$ ]] && fresh "$O/offer" || continue
      for rows in "${HELPED[@]}"; do
        BEATS=""; claim "$rows" || continue
        echo "push: $(date -u +%H:%M:%S) helping ${at:0:10} with $rows"
        set -m; help_tree "$at" "$rows" & work=$!; set +m; t0=$(date +%s)
        while kill -0 "$work" 2>/dev/null; do
          if measuring || ! fresh "$O/offer" || [ $(( $(date +%s) - t0 )) -gt "$LONGEST" ]; then kill -- "-$work" 2>/dev/null || true; echo "push: gave the rows back"; break; fi
          sleep 2
        done
        wait "$work" 2>/dev/null || true; give_back "$rows"; echo "push: $(date -u +%H:%M:%S) done"; break 2
      done
    done
  done
fi
# Rows that are red on the branch. ROW.red holds the lowest value measured on a pushed tip since the row turned red, and
# the push that turned it red; ROW names who repairs it (bash push.sh repairing ROW WHO). A speed or size row
# ("measured > limit") that is listed does not stop a push that measures at or below that lowest value: comparing with
# the newest tip instead would let the row climb join by join. Its limit stays, so it is red until it is back under it.
# Every other failure stops the push, also a row that this push turned red. A pushed tip that passes a row unlists it.
who() { cat "$REPAIRS/$1" 2>/dev/null || echo "nobody repairs it; take it: bash push.sh repairing $1 YOUR-THREAD"; }
if [ "${1:-}" = repairing ]; then
  ( set -C; echo "${*:3}, since $(date -u +%H:%M) UTC" > "$REPAIRS/$2" ) 2>/dev/null || echo -n "taken already: "
  cat "$REPAIRS/$2"; exit
fi
# The purity rows of pure-laws expect zero open steps and show as failed until they get there. They do not stop a push
# while no count rises (user 12-24 13:04): above the count written here, or above the lowest one of a pushed tip.
# These counts only go down: a row that reached zero stays listed at zero.
OPEN="open-lua 2 open-js 2 open-qc 2 open-tagged 2 open-linked 1"
open_most() { [[ " $OPEN " =~ \ $1\ ([0-9]+)\  ]] && echo "${BASH_REMATCH[1]}"; }
over() {
  sed -n -e 's/^law \([^ ]*\) FAIL \([0-9]*\) > [0-9]*$/\1 \2/p' \
    -e 's/^law \(open-[a-z]*\) FAIL \([0-9]*\) unverified, expected zero$/\1 \2/p' -e 's/^law \(open-[a-z]*\) ok$/\1 0/p' "$1" | sort -u
}
# What a failed row may measure at most: its listed lowest value; nothing for a row that is not listed.
at_most() {
  local listed open; listed=$(cut -d' ' -f1 "$REPAIRS/$1.red" 2>/dev/null || true); open=$(open_most "$1" || true)
  if [ -n "$open" ] && { [ -z "$listed" ] || [ "$open" -lt "$listed" ]; }; then echo "$open"
  elif [ -n "$open" ] || rows < "${WRITTEN[0]}" | grep -q "^$1 "; then echo "$listed"; fi
}
# A row with a limit that nobody listed may be red on the bare tip as well: it could be excused, whatever it measures here.
if_red_there() {
  local most; most=$(at_most "$1"); [ -z "$most" ] || { echo "$most"; return; }
  if [ -z "$(open_most "$1" || true)" ] && rows < "${WRITTEN[0]}" | grep -q "^$1 "; then echo 999999999999999; fi
}
# The parts of the check in which such rows failed.
unlisted_parts() {
  over "$1" | while read -r row _; do [ -n "$(at_most "$row")" ] || echo "$row"; done |
    awk 'NR==FNR { new[$1]; next } /^law .* FAIL/ && ($2 in new) { hit=1 } /^row / { if (hit) print $2; hit=0 }' - "$1" | sort -u
}
# When nothing but such rows stands in the way, the bare tip that this tree joined is measured and lists what is red there; then the same rule decides.
red_on_tip() {
  excused "$1" if_red_there || return 1
  local parts; parts=$(unlisted_parts "$1"); [ -n "$parts" ] || return 1
  echo "push: is it red on the bare tip too? measuring there:" $parts
  TIP=$TESTED bash "$0" measure-tip $parts > target/tip-parts.log 2>&1 || { tail -3 target/tip-parts.log; return 1; }
  excused "$1"
}
say_red() {
  local f row
  for f in "$REPAIRS"/*.red; do
    [ -f "$f" ] && ! grep -q '^0 ' "$f" || continue
    row=$(basename "$f" .red); echo "push: red on $B: $row at $(cat "$f"): $(who "$row")"
  done
}
# Every failed part of the check has failed laws, and each of them is a listed row with a limit or a purity row, at or below its lowest value.
# The second word names what says how much a row may measure: at_most, or if_red_there.
excused() {
  over "$1" | while read -r row v; do echo "$row $v $("${2:-at_most}" "$row")"; done |
    awk 'NR==FNR { if ($3 != "" && $2+0 <= $3+0) ok["law " $1 " FAIL"]; next }
         /^law .* FAIL/ { n++; if (!(($1 " " $2 " " $3) in ok)) bad=1 }
         /^check: [0-9]+ failing/ { if ($2+0 != n+0) bad=1; if (n) red["rows"]; n=0 }
         /^row / { if (n && !/killed/) red[$2]; n=0 }
         /^check: FAIL in / { said=1; for (i=4;i<=NF;i++) if (!($i in red)) bad=1 }
         END { exit bad || !said }' - "$1"
}
record_red() {
  local row v old by; by=$(git log -1 --first-parent --no-merges --invert-grep --grep='^Limits measured' --format='%h %s' | cut -c1-90)
  over "$1" | while read -r row v; do
    old=$(cut -d' ' -f1 "$REPAIRS/$row.red" 2>/dev/null || true)
    if [ -z "$old" ]; then echo "$v since ${SINCE:-the push of} $by" > "$REPAIRS/$row.red"
    elif [ "$v" -lt "$old" ]; then sed "s/^[0-9]*/$v/" "$REPAIRS/$row.red" > "$REPAIRS/$row.red.new" && mv "$REPAIRS/$row.red.new" "$REPAIRS/$row.red"; fi
  done
  sed -n 's/^law \([^ ]*\) ok$/\1/p' "$1" | grep -v '^open-' | while read -r row; do rm -f "$REPAIRS/$row.red" "$REPAIRS/$row"; done
  if grep -q '^check: PASS' "$1"; then find "$REPAIRS" -type f ! -name 'open-*.red' -delete; fi
}
# A commit that reached the branch past this script can leave rows red that no pushed tip has listed.
# "bash push.sh measure-tip hot-units facts" runs those parts of the check on the bare tip, in a worktree of its own, and
# lists what it measures there; nothing else lists a row by hand. A push does so itself when only such rows stand in its way.
if [ "${1:-}" = measure-tip ]; then
  [ $# -gt 1 ] || { echo "push: name the parts of the check to measure"; exit 1; }
  git fetch -q origin "$B"; HERE=$PWD; T=$PWD/target/tip; LOG=$HERE/target/tip-check.log
  [ -e "$T/.git" ] || git worktree add -q --detach "$T" "origin/$B"
  cd "$T"; git checkout -q --force --detach "${TIP:-origin/$B}"
  for s in $(git config -f .gitmodules --get-regexp path | cut -d' ' -f2); do [ -n "$(ls -A "$s" 2>/dev/null)" ] || { rmdir "$s" 2>/dev/null || true; ln -sfn "$HERE/$s" "$s"; }; done
  # A row whose limit only the measuring tree has is judged by that limit.
  mkdir -p target
  rows < "$HERE/${WRITTEN[0]}" | awk 'NR==FNR { tip[$1]; next } !($1 in tip) { printf " (%s)", $0 }' <(rows < "${WRITTEN[0]}") - > target/more-limits
  sed "\$ s/)\$/$(cat target/more-limits))/" "${WRITTEN[0]}" > "${WRITTEN[0]}.new" && mv "${WRITTEN[0]}.new" "${WRITTEN[0]}"
  cargo build --release --quiet; ./target/release/qx check "${@:2}" 2>&1 | tee "$LOG" || true
  SINCE="or before" record_red "$LOG"; say_red; exit
fi
# A worktree's tests/lua54, test262, tz, cldr and ucd are symlinks (type changes): they never count as changes.
[ -z "$(git status --porcelain --untracked-files=no | grep -v '^ T ')" ] || { echo "push: uncommitted changes"; git status --short --untracked-files=no | grep -v '^ T '; exit 1; }

[ ! -d tests/wast ] || [ -e tests/wast/i32.wast ] || git submodule update -q --init --depth 1 tests/wast
LOG=target/push-check.log
say_red
in_conflict() { git diff --name-only --diff-filter=U | grep -qxF "$1"; }
# The limits file of a joined tree is the tip's: a count measured on one side alone may be out of reach for the
# joined code, so only a check on the joined tree lowers it. Rows that this side added or deleted stay so, and so does a rise in ALLOWED.
join_limits() {
  awk 'FILENAME==ARGV[1] { if (NF==3) { from[$1]=$2; most[$1]=$3 } next } FILENAME==ARGV[2] { base[$1]; next } FILENAME==ARGV[3] { ours[$1]=$2; o[++n]=$1; next }
       ($1 in from) && $2==from[$1] && ($1 in ours) && ours[$1]+0 <= most[$1]+0 { $2=ours[$1] }
       ($1 in ours) || !($1 in base) { row[++m]=$1 " " $2; seen[$1] }
       END { for (i=1;i<=n;i++) if (!(o[i] in base) && !(o[i] in seen)) row[++m]=o[i] " " ours[o[i]]
             printf "("; for (i=1;i<=m;i++) printf "%s(%s)", (i>1?" ":""), row[i]; print ")" }' \
    <(allowed_rows) <(git show "$(git merge-base "$1" "$TESTED"):${WRITTEN[0]}" | rows) <(git show "$1:${WRITTEN[0]}" | rows) <(tip_limits) > "${WRITTEN[0]}"
}
# The type file is a list of groups of forms: a form that one side deleted goes, one that a side added stays.
# A union type that both sides changed is joined member by member; any other name that got a different new form on each
# side is a real conflict.
SHAPES=qc/shapes.qc
# One line per form: its group, a tab, the form.
forms() {
  git show ":$1:$SHAPES" | tr -s '\n ' '  ' | awk '{ n=length($0); d=0; for (i=1;i<=n;i++) { c=substr($0,i,1)
    if (c=="(" && ++d==2) at=i
    if (c==")") { if (d==2) { f=substr($0,at,i-at+1); if (g=="") g=f; else print g "\t" f } if (--d==0) g="" } } }'
}
merge_shapes() {
  in_conflict "$SHAPES" || return 0
  local d; d=$(mktemp -d)
  forms 1 > "$d/base"; forms 2 > "$d/ours"; forms 3 > "$d/theirs"
  awk -F'\t' 'function put(g, f) { if (!(g in group)) { group[g]; order[++n]=g } if (col[g]+length(f) > 200) { text[g]=text[g] "\n"; col[g]=0 } text[g]=text[g] " " f; col[g]+=length(f)+1 }
       function name(f,  w) { split(f, w, " "); return $1 "\t" w[1] " " w[2] }
       function members(f, m,  i, c, d, at, n) { for (i=1;i<=length(f);i++) { c=substr(f,i,1); if (c=="(") d++
           if (d==2 && at=="" && substr(f,i,4)=="(or ") { at=i+4; i+=3; continue }
           if (at!="" && ((c==" " && d==2) || (c==")" && d==2))) { if (i>at) m[++n]=substr(f,at,i-at); at=i+1 }
           if (c==")") d-- } return n }
       function union(old, ours, theirs,  A, B, C, na, nb, nc, i, was, us, out) {
         na=members(old,A); nb=members(ours,B); nc=members(theirs,C); if (!na || !nb || !nc) return ""
         for (i=1;i<=na;i++) was[A[i]]; for (i=1;i<=nb;i++) us[B[i]]; out=substr(theirs,1,index(theirs,"(or ")+2)
         for (i=1;i<=nc;i++) if (!(C[i] in was) || (C[i] in us)) { out=out " " C[i]; delete us[C[i]] }
         for (i=1;i<=nb;i++) if ((B[i] in us) && !(B[i] in was)) out=out " " B[i]
         return out "))" }
       FILENAME==ARGV[1] { b[$0]; old[name($2)]=$2; next } FILENAME==ARGV[2] { o[$0]; if (!($0 in b)) mine[name($2)]=$2; next }
       FILENAME==ARGV[3] { if (($0 in b) && !($0 in o)) { t[$0]; next } if (!($0 in b) && !($0 in o) && (name($2) in mine)) { u=union(old[name($2)], mine[name($2)], $2)
           if (u!="") { t[$1 "\t" mine[name($2)]]; put($1, u); next }
           print "push: changed on both sides: " name($2) > "/dev/stderr"; bad=1 } if (!($0 in t)) { t[$0]; put($1, $2) } next }
       !($0 in b) && !($0 in t) { t[$0]; put($1, $2) }
       END { for (i=1;i<=n;i++) print "(" order[i] "\n" text[order[i]] "\n)"; exit bad }' "$d/base" "$d/ours" "$d/theirs" "$d/./ours" > "$d/merged" || return 1
  cp "$d/merged" "$SHAPES"
}

merge_tip() {
  git fetch -q origin "$B"
  TESTED=$(git rev-parse "origin/$B")
  local ours; ours=$(git rev-parse HEAD)
  git merge-base --is-ancestor "$TESTED" "$ours" && return 0
  # Two files take edits from every push on few long lines, so their conflicts are settled entry by entry.
  if ! git merge -q --no-edit "$TESTED"; then
    [ -z "$(git diff --name-only --diff-filter=U | grep -vxF -e "${WRITTEN[0]}" -e "$SHAPES")" ] && merge_shapes || {
      git merge --abort || true
      echo "push: merge conflict, nothing pushed. Merge origin/$B by hand, commit, and start push.sh again."
      hold_place; exit 1
    }
    git checkout -q --theirs -- "${WRITTEN[0]}"; git add "${WRITTEN[0]}" "$SHAPES"; git commit -q --no-edit
  fi
  [ "$(git rev-parse HEAD)" != "$TESTED" ] || return 0
  join_limits "$ours"
  git diff --quiet -- "${WRITTEN[0]}" || git commit -q --amend --no-edit -- "${WRITTEN[0]}"
}

check() {
  local t0; t0=$(date +%s)
  offer; trap withdraw EXIT
  cargo build --release --quiet || { echo "push: the tree does not build"; exit 1; }
  "${CHECK[@]}" 2>&1 | tee "$LOG" || true
  git checkout -q -- "${WRITTEN[1]}"
  if [ "$(grep '^check: ' "$LOG" | tail -1)" = "check: PASS" ]; then echo "push: the check passed in $(( $(date +%s) - t0 )) s"
  elif excused "$LOG" || red_on_tip "$LOG"; then echo "push: only rows that are red on $B already failed, and none of them is worse here"
  else
    git checkout -q -- "${WRITTEN[@]}"
    over "$LOG" | while read -r row v; do [ "$v" = 0 ] || echo "push: $row: $(who "$row")"; done
    echo "push: the check did not pass"; exit 1
  fi
  keep_limits
}

# Commit the limits this green check lowered on this tree; a limit that rose is refused by limits_shrink.
keep_limits() {
  limits_stay
  git diff --quiet -- "${WRITTEN[0]}" && return 0
  local raised
  raised=$(awk 'NR==FNR { was[$1]=$2; next } ($1 in was) && $2+0 > was[$1]+0 { print $1 }' \
    <(git show "HEAD:${WRITTEN[0]}" | rows) <(rows < "${WRITTEN[0]}"))
  [ -z "$raised" ] || { git checkout -q -- "${WRITTEN[0]}"; echo "push: the check raised a limit ($raised)"; exit 1; }
  echo "push: limits measured lower on this tree:"; git diff -U0 -- "${WRITTEN[0]}" | grep '^[-+](' | rows | sort | uniq -u | head -20 || true
  git commit -q -m "Limits measured on the merged tree" -- "${WRITTEN[0]}"
}

# A row without a limit gets the count it measures now, so a limit goes only together with its row.
limits_stay() {
  local lost
  lost=$(awk 'NR==FNR { tip[$1]=$2; next } FILENAME==ARGV[2] { delete tip[$1]; next } $1=="law" && ($2 in tip) { print $2 " " tip[$2] }' \
    <(git show "$TESTED:${WRITTEN[0]}" | rows) <(git show "HEAD:${WRITTEN[0]}" | rows) "$LOG")
  [ -z "$lost" ] || { git checkout -q -- "${WRITTEN[0]}"; echo "push: limits are gone while their rows still run, nothing pushed. Put them back:"; echo "$lost"; exit 1; }
}
# Limits only shrink: no row of the merged tree may stand above the same row on the tip.
# A second worktree often links its test folders to another tree's. Committed ("git commit -a"), such a link replaces the submodule
# for everybody, and the checks then read whatever stands at that path, or nothing.
submodules_kept() {
  local s lost=""
  for s in $(git config --blob HEAD:.gitmodules --get-regexp path 2>/dev/null | cut -d' ' -f2); do
    [ "$(git ls-tree HEAD "$s" | cut -c1-6)" = 160000 ] || lost="$lost $s"
  done
  [ -z "$lost" ] || { echo "push: no submodule any more in this commit:$lost, nothing pushed"
    echo "push: put each back: git update-index --add --cacheinfo 160000,COMMIT,FOLDER, with COMMIT from git log --raw -- FOLDER"; exit 1; }
}
# Limits that the user allowed to rise, once: ROW FROM MOST. A push may write up to MOST while the tip still says FROM. As soon as
# the tip holds another number the line has no effect, and the row only goes down like every other.
# lua-image-bytes: user 12-25 04:10, the Lua runtime through mix, up to 2.05 MB.
# hot-units-compile-asked: user 12-25 18:01, the repairs of wrong results, up to 0.2%, for two pushes together.
ALLOWED="lua-image-bytes 1611716 2050000; hot-units-compile-asked 62036504 62160577"
# The limits of the tip. A count of 0 in a hot-units row says that nothing was measured: the last real number stands.
tip_limits() {
  local row n c was
  git show "$TESTED:${WRITTEN[0]}" | rows | while read -r row n; do
    if [ "$n" = 0 ] && [ "${row#hot-units-}" != "$row" ]; then
      for c in $(git log -40 --format=%h "$TESTED" -- "${WRITTEN[0]}"); do
        was=$(git show "$c:${WRITTEN[0]}" | rows | awk -v r="$row" '$1==r { print $2 }')
        [ "${was:-0}" = 0 ] || { n=$was; break; }
      done
    fi
    echo "$row $n"
  done
}
allowed_rows() { echo "$ALLOWED" | tr ';' '\n'; }
limits_shrink() {
  submodules_kept
  local raised
  raised=$(awk 'FILENAME==ARGV[1] { if (NF==3) { from[$1]=$2; most[$1]=$3 } next } FILENAME==ARGV[2] { tip[$1]=$2; next }
       ($1 in from) && tip[$1]==from[$1] && $2+0 <= most[$1]+0 { next } ($1 in tip) && $2+0 > tip[$1]+0 { print $1 " " tip[$1] " -> " $2 }' \
    <(allowed_rows) \
    <(tip_limits) <(rows < "${WRITTEN[0]}"))
  [ -z "$raised" ] || { echo "push: a limit rose against the tip, nothing pushed"; echo "$raised"; exit 1; }
}

# The push lock: after a green full check, threads push one at a time, oldest ticket first.
# A ticket is a file in QUEUE holding the second (epoch) until which its owner is alive; its owner renews it
# every few seconds for 5 minutes ahead, so a dead process drops out of the queue on its own.
# While it waits, a pusher merges each new tip and checks it (catch_up), so the holder only checks
# what landed in the last moments. GREEN (in this worktree's git dir) keeps the checked tree, its base and
# the ticket: push.sh started again on that tree (e.g. after a cut-off wait) skips the check and keeps its place.
# Sessions of the project share the queue in its project folder; elsewhere the queue is this machine's own.
GREEN="$(git rev-parse --absolute-git-dir)/push-green"
TICKET=""; BASE=""; RENEW=""
# A ticket is replaced in one step: a folder that has just filled up leaves the old one as it is.
alive_until() {
  [ -z "$TICKET" ] || { local new; new=$(dirname "$TICKET")/.new.$(basename "$TICKET"); { echo $(( $(date +%s) + $1 )) > "$new" && mv "$new" "$TICKET"; } 2>/dev/null || rm -f "$new"; }
}
renewing() { alive_until 300; ( while sleep 20; do alive_until 300; done ) & RENEW=$!; }
stop_renewing() { [ -z "$RENEW" ] || kill "$RENEW" 2>/dev/null || true; RENEW=""; }
free_lock() { stop_renewing; leave_place; }
green() { echo "$(git rev-parse HEAD) $BASE $TICKET" > "$GREEN"; }
not_green() { rm -f "$GREEN"; echo "$1, nothing pushed"; exit 1; }
# A tree that passed and then conflicts with the tip has to be joined by hand. Its place is held for HOLD seconds, and HELD/TICKET
# names the files it changes: a push that changes one of them waits until the joined tree has landed, every other push goes on.
HOLD=900
changed_files() { git diff --name-only "$(git merge-base HEAD "origin/$B")" HEAD | grep -vxF -e "${WRITTEN[0]}" -e "$SHAPES" | sort -u; }
hold_place() {
  [ -n "$TICKET" ] && [ -f "$GREEN" ] || return 0
  stop_renewing; room; changed_files > "$HELD/$(basename "$TICKET")" || true
  alive_until "$HOLD"; HOLDING=1
  echo "push: it passed, so its place is held for $(( HOLD / 60 )) minutes: pushes that change the same files wait for it"
}
leave_place() { [ -z "${HOLDING:-}" ] || return 0; [ -z "$TICKET" ] || rm -f "$HELD/$(basename "$TICKET")" "$TICKET"; TICKET=""; }
# Whether the older ticket $1 is held for a hand join that this push does not touch.
passes_by() { [ -f "$HELD/$(basename "$1")" ] && [ -z "$(changed_files | grep -xF -f "$HELD/$(basename "$1")")" ]; }
# Merge the tip and, when it moved, run the push check on the merged tree; the ticket stays renewed meanwhile.
catch_up() {
  local before=$TESTED
  merge_tip
  [ "$before" != "$TESTED" ] || return 0
  limits_shrink
  renewing
  # This tree passed the whole push check; commits that landed meanwhile passed theirs (user 12-24 00:19:
  # "if a few commits landed, and you passed checks - push!"). BASE stays the last tip that a check here covered.
  echo "push: the tip moved; the joined tree must build and type"
  ( joined ) || { stop_renewing; not_green "push: the joined tree does not build or type"; }
  stop_renewing; green
}
# set -e does not hold inside "( ... ) ||", so each step says itself that it failed.
joined() {
  cargo build --release --quiet || return 1
  ./target/release/qx show zero 2>&1 | tail -9
}
# After a push of a joined tree: the check on it, outside the queue. Lower counts it measures are pushed while the
# tip is still the checked tree; otherwise the next check measures them on the newer tip.
check_pushed() {
  [ "$BASE" != "$TESTED" ] || { record_red "$LOG"; return 0; }
  echo "push: checking the pushed tip"
  local pushed; pushed=$(git rev-parse HEAD); room
  local ok=1; ( check ) || ok=0
  record_red "$LOG"; say_red
  [ "$ok" = 1 ] || { echo "push: PUSHED, but the check fails on it: repair $B now"; exit 1; }
  [ "$(git rev-parse HEAD)" = "$pushed" ] || git push -q origin "HEAD:$B" 2>/dev/null || { git reset -q --hard "$pushed"; echo "push: the tip moved; the next check lowers the limits"; }
}
# What the check leaves out runs after every push, outside the queue; runs whose program and input are the same as before are not repeated.
# cleaned-laws: the generator in full on each compiler, clean-up included (the check compares them before their clean-up).
# projection-laws is in no row of the check; "law all rest" holds every other group without the rows of the check (residual-laws, jones-js, types, shape-group, smoke tests, start time, sizes).
# A law that turned red is said once per push until it passes; only a new one makes the push end with an error.
AFTER=(cleaned-laws projection-laws "law all rest")
after_push() {
  room
  local w log=target/after-push.log new was
  echo "push: the groups that the check leaves out"; : > "$log"
  for w in "${AFTER[@]}"; do
    echo "group $w" >> "$log"; "${CHECK[0]}" check $w >> "$log" 2>&1 && continue
    sed -n "/^group $w\$/,\$ p" "$log" | grep -q '^law .* FAIL' || echo "law group-$w FAIL it ended without a failed law" >> "$log"
  done
  [ -f "$AFTER_RED" ] && was=$(cat "$AFTER_RED") || { was=""; new=first; }
  local red ok at; at=$(git log -1 --format='%h' "origin/$B")
  red=$(sed -n 's/^law \(.*\) FAIL .*/\1/p' "$log" | sort -u); ok=$(sed -n 's/^law \(.*\) ok$/\1/p' "$log" | sort -u)
  awk -F'\t' -v at="$at" 'FILENAME==ARGV[1] { was[$1]=$2; next } FILENAME==ARGV[2] { delete was[$1]; next } NF { if (!($1 in was)) was[$1]=at } END { for (n in was) if (n != "") print n "\t" was[n] }' \
    <(echo "$was") <(comm -23 <(echo "$ok") <(echo "$red")) <(echo "$red") | sort > "$AFTER_RED.$$"; mv "$AFTER_RED.$$" "$AFTER_RED"
  [ ! -s "$AFTER_RED" ] || { echo "push: red outside the check, with the push that showed it first:"; cat "$AFTER_RED"; }
  [ "${new:-}" = first ] || new=$(comm -13 <(echo "$was" | cut -f1 | sort -u) <(echo "$red"))
  [ -z "$new" ] || [ "$new" = first ] || { AFTER_RC=1; echo "push: PUSHED, but these laws turned red: repair $B now"; echo "$new"; while read -r w; do grep -F "law $w FAIL" "$log" | tail -1 | cut -c1-400; done <<< "$new"; }
}
AFTER_RC=0
first_ticket() {
  local now; now=$(date +%s)
  for t in $(ls "$QUEUE" | LC_ALL=C sort); do
    [ "$(cat "$QUEUE/$t" 2>/dev/null || echo 0)" -ge "$now" ] 2>/dev/null || { rm -f "$QUEUE/$t" "$HELD/$t"; continue; }
    [ "$QUEUE/$t" = "$TICKET" ] || ! passes_by "$QUEUE/$t" || continue
    echo "$QUEUE/$t"; return
  done
}

# A tree made from one that passed here, joined by hand with a tip of $B, while its place is still held: it runs qx show zero and
# the push check, where the row memo runs only the rows whose inputs the join changed. Then it goes first.
hand_joined() {
  [ -f "$GREEN" ] || return 1
  local passed; passed=$(cut -d' ' -f1 "$GREEN"); TICKET=$QUEUE/$(basename "$(cut -d' ' -f3 "$GREEN")")
  if git merge-base --is-ancestor "$passed" HEAD 2>/dev/null && [ "$(cat "$TICKET" 2>/dev/null || echo 0)" -ge "$(date +%s)" ]; then
    git fetch -q origin "$B"; BASE=$(git merge-base HEAD "origin/$B"); return 0
  fi
  leave_place; return 1
}
if [ -f "$GREEN" ] && [ "$(cut -d' ' -f1 "$GREEN")" = "$(git rev-parse HEAD)" ]; then
  BASE=$(cut -d' ' -f2 "$GREEN"); TICKET=$QUEUE/$(basename "$(cut -d' ' -f3 "$GREEN")"); TESTED=$BASE
  echo "push: this tree passed already; back in the queue"
elif hand_joined; then
  TESTED=$BASE
  echo "push: a passed tree joined by hand with the tip; checking what the join changed, its place is held"
  trap 'stop_renewing; [ -f "$GREEN" ] || leave_place' EXIT; mkdir -p "$HELD"; changed_files > "$HELD/$(basename "$TICKET")" || true; renewing
  limits_shrink
  ( joined ) || not_green "push: the joined tree does not build or type"
  ( check ) || { rm -f "$GREEN"; echo "push: nothing pushed"; exit 1; }
  stop_renewing
else
  rm -f "$GREEN"
  merge_tip
  limits_shrink
  ( check ) || { echo "push: nothing pushed"; exit 1; }
  BASE=$TESTED
fi
room
now_ns() {
  local n; n=$(date +%s%N 2>/dev/null || true)
  case "$n" in
    *[!0-9]*|"") python3 -c 'import time; print(time.time_ns())' 2>/dev/null || perl -MTime::HiRes=time -e 'printf "%d\n", time()*1e9' 2>/dev/null || printf '%s000000000\n' "$(date +%s)" ;;
    *) printf '%s\n' "$n" ;;
  esac
}
[ -n "$TICKET" ] && [ -f "$TICKET" ] || TICKET="$QUEUE/$(now_ns).$(hostname).$$"
alive_until 300; green
# A failed waiter leaves the queue at once; a cut-off one (still green) keeps its place.
trap 'stop_renewing; [ -f "$GREEN" ] || leave_place' EXIT
said=""
while [ "$(first_ticket)" != "$TICKET" ]; do
  [ -n "$said" ] || { echo "push: waiting in the queue; if this is cut off, start push.sh again on this tree: it keeps its place"; said=1; }
  catch_up
  room; alive_until 300; sleep 5
done
trap free_lock EXIT
# The holder keeps its turn as long as each joined tree builds and types: a tip moved by a push from outside
# the queue costs a build and qx show zero, never the turn.
while :; do
  catch_up
  git push -q origin "HEAD:$B" 2>/dev/null && { rm -f "$GREEN"; echo "push: done $(git rev-parse --short HEAD)"; free_lock; after_push; check_pushed; exit $AFTER_RC; }
  alive_until 300
done
