#!/usr/bin/env bash
# The one way to push to v2-experimental: bash push.sh, in your worktree, everything committed (see AGENTS.md).
# Nothing here lasts longer than 60 seconds. Before the push: the programs of tests/ on your commit, join the tip, build, types and purity of all sources, nothing written twice,
# QC in its one printed form (qx lint), limits only go down. After the push: one round of the other rows on the pushed tree, those checked longest ago first. A row that is not
# done when the round ends goes on in the next one from the results it has kept; bash push.sh round starts one by hand.
set -euo pipefail
SECONDS=0
B=v2-experimental
WRITTEN=(qc/qx/quench-limits.qc tests/push-262.txt)
rows() { grep -o '([^() ]* [0-9][0-9]*)' | tr -d '()'; }

cd "$(git rev-parse --show-toplevel)"
# What passed or ran on the same inputs in any tree is not run again: the rows, the programs inside a row, their instruction counts.
# rounds/ROW says how a row ended last and since which commit; rounds/ROW.who names who repairs it.
COMMON=${QUENCH_SHARED:-/mnt/project-files/handoff/rewrite}
OWN="${TMPDIR:-/tmp}/quench-shared"
[ -n "${QUENCH_SHARED:-}" ] || [ -d /mnt/project-files ] || COMMON=$OWN
mkdir -p target
shared() { mkdir -p "$1" "$(dirname "$2")"; [ "$(readlink "$2")" = "$1" ] || { rm -rf "$2"; ln -s "$1" "$2"; }; }
use_store() { shared "$1/row-memo" target/qx-row-memo; shared "$1/kept-runs" target/qx-kept-runs; shared "$1/kept-counts" target/qx-keep/count; shared "$1/rounds" target/qx-rounds; }
takes_files() {
  local ok=1 f="$1/.room.$(hostname).$$"
  { mkdir -p "$1" && echo room > "$f" && [ "$(cat "$f")" = room ] && ok=0; } 2>/dev/null || true
  rm -f "$f" 2>/dev/null || true; return $ok
}
if takes_files "$COMMON"; then use_store "$COMMON"; else echo "push: $COMMON takes no files; going on with $OWN"; use_store "$OWN"; fi

who() { cat "target/qx-rounds/$1.who" 2>/dev/null || echo "nobody repairs it; take it: bash push.sh repairing $1 YOUR-THREAD"; }
if [ "${1:-}" = repairing ]; then
  ( set -C; echo "${*:3}, since $(date -u +%H:%M) UTC" > "target/qx-rounds/$2.who" ) 2>/dev/null || echo -n "taken already: "
  cat "target/qx-rounds/$2.who"; exit
fi
say_red() {
  local f row
  for f in target/qx-rounds/*; do
    row=$(basename "$f"); [ -f "$f" ] && [ "${row%.who}" = "$row" ] || continue
    if grep -qE '^(failed|too-slow) ' "$f"; then echo "push: $row $(head -1 "$f"): $(who "$row")"; else rm -f "$f.who"; fi
  done
}
# A worktree's tests/lua54, test262, tz, cldr and ucd are symlinks (type changes): they never count as changes.
clean_tree() { [ -z "$(git status --porcelain --untracked-files=no | grep -v '^ T ')" ] || { echo "push: uncommitted changes"; git status --short --untracked-files=no | grep -v '^ T '; exit 1; }; }
clean_tree

in_conflict() { git diff --name-only --diff-filter=U | grep -qxF "$1"; }
# The limits file of a joined tree is the tip's: a count measured on one side alone may be out of reach for the
# joined code, so only a check on the joined tree lowers it. Rows that this side added or deleted stay so, and so does a rise in ALLOWED.
join_limits() {
  awk 'FILENAME==ARGV[1] { if (NF==3) { from[$1]=$2; most[$1]=$3 } next } FILENAME==ARGV[2] { base[$1]; next } FILENAME==ARGV[3] { ours[$1]=$2; o[++n]=$1; next }
       ($1 in from) && $2==from[$1] && ($1 in ours) && ours[$1]+0 <= most[$1]+0 { $2=ours[$1] }
       ($1 in ours) || !($1 in base) { row[++m]=$1 " " $2; seen[$1] }
       END { for (i=1;i<=n;i++) if (!(o[i] in base) && !(o[i] in seen)) row[++m]=o[i] " " ours[o[i]]
             printf "("; for (i=1;i<=m;i++) printf "%s(%s)", (i>1?"\n ":""), row[i]; print ")" }' \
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
  cp "$d/merged" "$SHAPES"; ./target/release/qx lint fix "$SHAPES"
}
# Once the tip is printed (qx lint fix), a branch from before that is printed too, and so is the commit that both come from: a line that
# only changed its place is no conflict then. The printed commit has no history; it is only what the two sides are compared with.
is_printed() { git show "$1:${WRITTEN[0]}" | grep -q '(lint-printed-form 0)'; }
printed_base() {
  local d; d=$(mktemp -d)
  git archive "$1" qc bench | tar x -C "$d"
  (cd "$d" && find qc bench -name '*.qc') | sed "s|^|$d/|" | xargs ./target/release/qx lint fix > /dev/null || return 1
  export GIT_INDEX_FILE="$d/index"
  git read-tree "$1"; (cd "$d" && find qc bench -name '*.qc') | while read -r f; do echo "100644 $(git hash-object -w "$d/$f")	$f"; done | git update-index --index-info
  git write-tree; unset GIT_INDEX_FILE; rm -rf "$d"
}
merge_printed() {
  local from; from=$(printed_base "$(git merge-base HEAD "$1")") || return 1
  ./target/release/qx lint fix || return 1
  git diff --quiet -- qc bench || git commit -q -m "Printed by qx lint fix" -- qc bench
  local rc=0; git merge-recursive "$from" -- HEAD "$1" || rc=$?
  git rev-parse "$1" > "$(git rev-parse --git-path MERGE_HEAD)"; echo "Merge the printed tip" > "$(git rev-parse --git-path MERGE_MSG)"
  [ $rc = 0 ] && git commit -q --no-edit
}
join() { if is_printed "$1" && ! is_printed "$(git merge-base HEAD "$1")"; then merge_printed "$1"; else git merge -q --no-edit "$1"; fi; }

merge_tip() {
  within_gate git fetch -q origin "$B"
  TESTED=$(git rev-parse "origin/$B")
  local ours; ours=$(git rev-parse HEAD)
  git merge-base --is-ancestor "$TESTED" "$ours" && return 0
  # Two files take edits from every push on few long lines, so their conflicts are settled entry by entry.
  if ! join "$TESTED"; then
    [ -z "$(git diff --name-only --diff-filter=U | grep -vxF -e "${WRITTEN[0]}" -e "$SHAPES")" ] && merge_shapes || {
      git merge --abort || true
      echo "push: merge conflict, nothing pushed. Merge origin/$B by hand, commit, and start push.sh again."
      exit 1
    }
    git checkout -q --theirs -- "${WRITTEN[0]}"; git add "${WRITTEN[0]}" "$SHAPES"; git commit -q --no-edit
  fi
  [ "$(git rev-parse HEAD)" != "$TESTED" ] || return 0
  join_limits "$ours"
  git diff --quiet -- "${WRITTEN[0]}" || git commit -q --amend --no-edit -- "${WRITTEN[0]}"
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
# open-functions-mix: user 12-28 14:54, a correction: 593 was measured wrongly, 691 is the true count.
ALLOWED="lua-image-bytes 1611716 2050000; hot-units-compile-asked 62036504 62160577; open-functions-mix 593 691"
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

# Everything that a push waits for, in one minute together. What was found so far is kept, so a run that was stopped goes on from there.
# The gate includes every join attempt. Reserve a second to kill a stuck child and one for cleanup.
readonly GATE_END=58
within_gate() {
  local left=$(( GATE_END - SECONDS ))
  if (( left <= 0 )); then echo "push: gate deadline reached" >&2; return 124; fi
  timeout -k 1 "$left" "$@"
}
before_push() {
  local rc=0 zero copies
  within_gate cargo build --release --quiet || rc=$?
  if [ $rc = 0 ]; then within_gate ./target/release/qx lint limits || rc=$?; fi
  if [ $rc = 0 ]; then
    within_gate ./target/release/qx show zero > target/push-zero.log 2>&1 & zero=$!
    within_gate ./target/release/qx check copies > target/push-copies.log 2>&1 & copies=$!
    wait $zero || rc=$?; wait $copies || rc=$?
  fi
  git checkout -q -- "${WRITTEN[@]}"
  [ $rc != 124 ] || { echo "push: stopped at the gate deadline, nothing pushed. Start push.sh again: it goes on from what is kept"; exit 1; }
  [ $rc = 0 ] || { grep -hE 'FAIL|error|refused|:[0-9]+:| [1-9][0-9]* untyped' target/push-zero.log target/push-copies.log 2>/dev/null | head -20 || true; echo "push: nothing pushed; the whole output is in target/push-zero.log and target/push-copies.log"; exit 1; }
}
# Wrong results stop a push: every program of tests/ that judges itself runs, with and without the JIT, on the binary of your own commit.
# That is before the join: with the tip in it, each push of somebody else would ask for another binary. A join that was made here from a
# commit that passed counts as passed. Only what a change reaches runs again (tests/results.sh).
RESULTS_OF=target/push-results-of
passed_results() { git rev-parse HEAD >> "$RESULTS_OF"; }
# A clean merge of the tip into a commit that passed, made here or by hand, adds nothing of your own.
results_known() {
  local at=${1:-HEAD}
  while :; do
    grep -qxF "$(git rev-parse "$at")" "$RESULTS_OF" 2>/dev/null && return 0
    git rev-parse -q --verify "$at^2" > /dev/null && git merge-base --is-ancestor "$at^2" "origin/$B" || return 1
    [ "$(git merge-tree --write-tree "$at^1" "$at^2" 2>/dev/null)" = "$(git rev-parse "$at^{tree}")" ] || return 1
    at="$at^1"
  done
}
# The images that count what a compile costs are linked apart from the binary. One that does not link measures nothing, and no other step says so.
images_link() {
  local x
  for x in x.js x.lua; do
    within_gate ./target/release/qx show uncollected "$x" > target/push-link.log 2>&1 || { local rc=$?; [ $rc = 124 ] || { echo "push: the image that measures compiles does not link ($x):"; tail -n 3 target/push-link.log; }; return $rc; }
  done
}
right_results() {
  local rc=0 from
  within_gate git fetch -q origin "$B"; results_known && return 0
  from=$(git merge-base HEAD "origin/$B")
  if ! git diff --quiet "$from" HEAD -- src Cargo.toml Cargo.lock 'tests/*.lua' 'tests/*.js' tests/results.sh qc ':!qc/qx/check' ":!${WRITTEN[0]}"; then
    within_gate cargo build --release --quiet || rc=$?
    [ $rc != 0 ] || within_gate ./target/release/qx build-dev > target/push-build.log 2>&1 || { rc=$?; [ $rc = 124 ] || tail -n 5 target/push-build.log; }
    [ $rc != 0 ] || within_gate sh tests/results.sh || rc=$?
    [ $rc != 0 ] || images_link || rc=$?
  fi
  if [ $rc = 124 ] && grep -qE 'error|refused|row-lies|row-misfit' target/push-build.log 2>/dev/null; then
    echo "push: the build failed (qx build-dev), nothing pushed:"; grep -hE 'error|refused|row-lies|row-misfit' target/push-build.log | head -5; exit 1
  fi
  [ $rc != 124 ] || { echo "push: stopped at the gate deadline in the result tests, nothing pushed. Run target/release/qx build-dev by hand and read its exit code: a failed build stops here too. Then start push.sh again"; exit 1; }
  [ $rc = 0 ] || { echo "push: a program of tests/ gives a wrong result, or the binary or the image that measures compiles does not build; nothing pushed"; exit 1; }
  passed_results
}
# One round on the tree of the last push. A count that it measured lower goes out while the tip is still this tree.
round() {
  local rc=0
  within_gate ./target/release/qx lint limits || rc=$?
  # Leave time for the round to record unfinished rows and for cleanup.
  local end=$(( $(date +%s) + GATE_END - SECONDS - 3 ))
  within_gate env QX_ROUND_END="$end" ./target/release/qx check round "$(git rev-parse --short HEAD)" "$@" 2>&1 | tee target/push-round.log || rc=$?
  git checkout -q -- "${WRITTEN[1]}"
  git diff --quiet -- "${WRITTEN[0]}" || {
    TESTED=$(git rev-parse HEAD)
    if ( limits_shrink ); then git commit -q -m "Limits measured on the pushed tree" -- "${WRITTEN[0]}"; within_gate git push -q origin "HEAD:$B" 2>/dev/null || git reset -q --keep HEAD^; else git checkout -q -- "${WRITTEN[0]}"; fi
  }
  say_red; return $rc
}
if [ "${1:-}" = round ]; then round "${@:2}"; exit; fi
# QC goes out in its printed form, whatever form it was written in.
print_own() { within_gate ./target/release/qx lint fix; git diff --quiet -- qc bench || git commit -q -m "Printed by qx lint fix" -- qc bench; }
print_own; right_results
for _ in 1 2 3; do
  merge_tip; passed_results; limits_shrink; before_push
  if within_gate git push -q origin "HEAD:$B" 2>/dev/null; then echo "push: done $(git rev-parse --short HEAD)"; round || echo "push: PUSHED; the rows named above are red on $B"; exit 0; fi
  if (( SECONDS >= GATE_END )); then
    echo "push: deadline reached during publication. Check the remote tip before retrying."; exit 1
  fi
  echo "push: the tip moved; joining it"
done
echo "push: the tip moved three times, nothing pushed. Start push.sh again"; exit 1
