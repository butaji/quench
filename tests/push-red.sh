#!/usr/bin/env bash
# push.sh and rows that are red on the branch, in a throw-away repository with a check that measures what the test says.
set -euo pipefail
PUSH=$(cd "$(dirname "$0")/.." && pwd)/push.sh
T=$(mktemp -d); helper() { sed -n 's/.*(process \([0-9]*\)).*/\1/p' "$T/help.log" 2>/dev/null; }; trap 'kill $(helper) 2>/dev/null || true; rm -rf "$T"' EXIT
export HOME=$T QUENCH_SHARED=$T/shared PATH=$T/bin:$PATH
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
mkdir "$T/bin"; printf '#!/bin/sh\nmkdir -p target/release && ln -sfn ../../qx target/release/qx\n' > "$T/bin/cargo"
git init -q --bare "$T/origin"; git clone -q "$T/origin" "$T/a" 2>/dev/null; cd "$T/a"; git checkout -q -b v2-experimental
mkdir -p qc/qx tests target/release; echo target > .gitignore; echo '((speed 10))' > qc/qx/quench-limits.qc; echo > tests/push-262.txt
# The tree's own files say what the check measures: "speed" a number, "answer" ok or wrong.
cat > qx <<'Q'
#!/bin/sh
[ "$1" = show ] && exit 0
case "$2" in
  projection-laws) if [ -f late ]; then echo "law late one FAIL $(cat late)"; exit 1; else echo "law late one ok"; exit 0; fi;;
  cleaned-laws|residual-laws|jones-js|types|shape-group|law) echo "law $2 ok"; exit 0;;
esac
bad=""
if [ "$(cat speed)" -gt 10 ]; then echo "law speed FAIL $(cat speed) > 10"; bad=" hot"; else echo "law speed ok"; fi
echo "row hot 5 ms"
if [ "$(cat answer)" = ok ]; then echo "law answer ok"; else echo "law answer FAIL wrong"; bad="$bad laws"; fi
echo "row laws 5 ms"
if [ "$(cat open)" = 0 ]; then echo "law open-lua ok"; else echo "law open-lua FAIL $(cat open) unverified, expected zero"; bad="$bad pure-laws"; fi
echo "row pure-laws 5 ms"
[ -z "$bad" ] && { echo "check: PASS"; exit 0; }
echo "check: FAIL in$bad"; exit 1
Q
chmod +x qx "$T/bin/cargo"; ln -s ../../qx target/release/qx
echo 10 > speed; echo ok > answer; echo 0 > open; git add -A; git commit -qm start; git push -q origin v2-experimental
n=0
try() { # WANT NAME SPEED ANSWER [OPEN]: push a change and compare with "in" or "out"
  n=$((n+1)); echo "$3" > speed; echo "$4" > answer; echo "${5:-0}" > open; echo $n > change; git add -A; git commit -qm "change $n"
  local got=in; bash "$PUSH" > "$T/log" 2>&1 || true
  git fetch -q; [ "$(git rev-parse origin/v2-experimental)" = "$(git rev-parse HEAD)" ] || got=out
  [ "$got" = "$1" ] || { cat "$T/log"; echo "push-red: $2: wanted $1, got $got"; exit 1; }
  [ "$got" = in ] || git reset -q --hard origin/v2-experimental
}
red() { cut -d' ' -f1 "$QUENCH_SHARED/quench-repairs/speed.red" 2>/dev/null || echo none; }
is() { [ "$2" = "$3" ] || { cat "$T/log"; echo "push-red: $1: wanted $2, got $3"; exit 1; }; }
try out "a push that turns a row red" 12 ok
# The row turns red on the branch: a join does that, here a push past the script; the check of the pushed tip lists it.
echo 14 > speed; git commit -qam joined; git push -q origin v2-experimental
try out "a wrong answer beside a red row that is not listed" 14 wrong; is "nothing is measured for a wrong answer" none "$(red)"
try out "a push that is worse than a red row that is not listed" 15 ok; is "the bare tip lists its own value" 14 "$(red)"
rm "$QUENCH_SHARED/quench-repairs/speed.red"; try in "a push that is not worse than a red row that is not listed" 14 ok; is "the row is listed" 14 "$(red)"
try in "a push that is not worse" 14 ok
grep -q "red on v2-experimental: speed at 14.*nobody repairs it" "$T/log" || { cat "$T/log"; echo "push-red: the red row was not named"; exit 1; }
try out "a second push that makes the red row worse" 15 ok
try in "a push that is better, still red" 12 ok; is "the lowest value is kept" 12 "$(red)"
try out "a push above the lowest value" 13 ok
try out "a wrong answer beside a red row" 12 wrong
is "the limit stays" "((speed 10))" "$(cat qc/qx/quench-limits.qc)"
sed 's/(speed 10)//' qc/qx/quench-limits.qc > qc/qx/quench-limits.qc.tmp && mv qc/qx/quench-limits.qc.tmp qc/qx/quench-limits.qc; try out "a push that takes out the limit of a row that still runs" 10 ok; is "the limit is back" "((speed 10))" "$(cat qc/qx/quench-limits.qc)"
try in "a push that repairs the row" 10 ok; is "a repaired row is unlisted" none "$(red)"
try out "the row turned red again" 12 ok
# A join by the script keeps limits whose names have a dot.
echo '((speed 10) (loop.js 5))' > qc/qx/quench-limits.qc; rm -f "$QUENCH_SHARED/quench-repairs/speed.red"; try in "a push that adds a limit" 10 ok
git branch -q side HEAD~1; echo here > here; git add -A; git commit -qm here; git push -q origin v2-experimental; git checkout -q side; echo there > there; git add -A; git commit -qm there
bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q; is "the joined tree keeps it" "((speed 10) (loop.js 5))" "$(git show origin/v2-experimental:qc/qx/quench-limits.qc)"
git show origin/v2-experimental:there > /dev/null; git checkout -q v2-experimental; git reset -q --hard origin/v2-experimental; try out "the row turned red once more" 12 ok
# A limit that the user allowed to rise does so once, up to its most, also when the script joins a newer tip.
git reset -q --hard origin/v2-experimental; limit() { git show origin/v2-experimental:qc/qx/quench-limits.qc; }
rise() { echo "((speed 10) (loop.js $1))" > qc/qx/quench-limits.qc; }
rise 8; try out "a limit that nobody allowed to rise" 10 ok
sed 's/^ALLOWED=.*/ALLOWED="loop.js 5 9"/' "$PUSH" > "$T/push.sh"; ASIS=$PUSH; PUSH=$T/push.sh
rise 10; try out "a limit above what was allowed" 10 ok
git branch -q rising; echo again > here; git commit -qam again; git push -q origin v2-experimental; git checkout -q rising; rise 8; git commit -qam rise
bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q; is "the joined tree holds the allowed limit" "((speed 10) (loop.js 8))" "$(limit)"; is "the join holds the tip" again "$(git show origin/v2-experimental:here)"
git checkout -q v2-experimental; git reset -q --hard origin/v2-experimental; git branch -q -D rising
rise 9; try out "a second rise of the same limit" 10 ok; PUSH=$ASIS
# A count of 0 in a hot-units row measured nothing: the last real number stands.
git reset -q --hard origin/v2-experimental; counted() { echo "((speed 10) (loop.js 8) (hot-units-a.js $1))" > qc/qx/quench-limits.qc; }
counted 7; git commit -qam "a real count"; counted 0; git commit -qam "a false count"; git push -q origin v2-experimental
counted 8; try out "a limit above the last real count" 10 ok
counted 7; try in "the last real count put back in place of a false 0" 10 ok
# The groups that the check leaves out run after the push: a law that turns red there is said as new once, then listed until it passes.
git reset -q --hard origin/v2-experimental; echo wrong > late; try in "a push that turns a law outside the check red" 10 ok
grep -q "these laws turned red" "$T/log" && grep -qx "late one" "$T/log" || { cat "$T/log"; echo "push-red: the new red law was not said"; exit 1; }
try in "a push on top of it" 10 ok; ! grep -q "these laws turned red" "$T/log" && grep -q "^late one" "$T/log" || { cat "$T/log"; echo "push-red: the old red law is not listed, or listed as new"; exit 1; }
git rm -q late; try in "a push that repairs it" 10 ok; ! grep -q "^late one" "$T/log" || { cat "$T/log"; echo "push-red: the repaired law is still listed"; exit 1; }
# The count of open purity steps: at most the one in push.sh, then at most the lowest one of a pushed tip.
rm -f "$QUENCH_SHARED/quench-repairs/open-lua.red"
try out "more open steps than push.sh allows" 10 ok 3
try in "open steps that do not rise" 10 ok 2
try out "a wrong answer beside open steps" 10 wrong 2
try out "a speed row that turns red beside open steps" 12 ok 2
try in "fewer open steps" 10 ok 1
try out "open steps that rise again" 10 ok 2
try in "no open steps" 10 ok 0
try out "open steps after none" 10 ok 1
# A submodule that a commit turned into a link to another tree's folder.
printf '[submodule "data"]\n\tpath = data\n\turl = ../data\n' > .gitmodules; git add .gitmodules; git update-index --add --cacheinfo "160000,$(git rev-parse HEAD),data"; mkdir data
git commit -qm submodule; bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q; is "a submodule is pushed" "$(git rev-parse HEAD)" "$(git rev-parse origin/v2-experimental)"
rmdir data; ln -s /elsewhere data; git commit -qam "a link"; bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q
is "a link in a submodule's place" "$(git rev-parse HEAD^)" "$(git rev-parse origin/v2-experimental)"; grep -q "no submodule any more in this commit: data" "$T/log" || { cat "$T/log"; exit 1; }
git reset -q --hard HEAD^; git rm -q --cached data; git rm -qf .gitmodules; git commit -qm "no submodule"; git push -q origin HEAD:v2-experimental
# A push that passed and then conflicts keeps its place: one that changes the same file waits for the join by hand, any other goes on.
git fetch -q; for c in p q r; do git clone -q "$T/origin" "$T/$c/w" -b v2-experimental; done
sed 's|^bad=""|[ ! -x ../at-check ] \|\| ../at-check; bad=""|' "$T"/p/w/qx > "$T"/p/w/qx.tmp && mv "$T"/p/w/qx.tmp "$T"/p/w/qx && chmod +x "$T"/p/w/qx; (cd "$T/p/w"; mkdir -p target; git update-index --assume-unchanged qx; echo passed > shared; git add shared; git commit -qm passed)
printf '#!/bin/sh\nrm "$0"; cd %s/q/w; echo first > shared; git add shared; git commit -qm first; git push -q origin v2-experimental\n' "$T" > "$T/p/at-check"; chmod +x "$T/p/at-check"
run_timeout() {
  local t=$1; shift
  if command -v timeout >/dev/null 2>&1; then timeout "$t" "$@"
  elif command -v gtimeout >/dev/null 2>&1; then gtimeout "$t" "$@"
  else python3 -c 'import os,signal,subprocess,sys; t=int(sys.argv[1]); p=subprocess.Popen(sys.argv[2:], start_new_session=True)
try: sys.exit(p.wait(timeout=t))
except subprocess.TimeoutExpired:
 try: os.killpg(p.pid, signal.SIGKILL)
 except OSError: pass
 p.wait(); sys.exit(124)' "$t" "$@"
  fi
}
in_tree() { (cd "$T/$1/w"; run_timeout "$2" bash "$PUSH" > "$T/log" 2>&1) || true; git fetch -q; }
landed() { git merge-base --is-ancestor "$(git -C "$T/$1/w" rev-parse HEAD)" origin/v2-experimental && echo in || echo out; }
in_tree p 60; is "a passed push that conflicts" out "$(landed p)"; grep -q "its place is held" "$T/log" || { cat "$T/log"; exit 1; }
(cd "$T/r/w"; echo other > other; git add other; git commit -qm other); in_tree r 60; is "a push of another file goes on" in "$(landed r)"
(cd "$T/q/w"; git pull -q --no-edit origin v2-experimental; echo again > shared; git commit -qam again); in_tree q 12; is "a push of the same file waits" out "$(landed q)"; grep -q "waiting in the queue" "$T/log" || { cat "$T/log"; exit 1; }
(cd "$T/p/w"; git fetch -q; git merge -q origin/v2-experimental >/dev/null || true; echo both > shared; git add shared; git commit -qm "joined by hand"); in_tree p 60; is "the join by hand lands first" in "$(landed p)"
is "nothing is held any more" "" "$(ls "$QUENCH_SHARED/push-held")"
rm -rf "$T/p" "$T/q" "$T/r" "$QUENCH_SHARED/push-queue"; git reset -q --hard origin/v2-experimental
# A row of the running check that another machine claimed: its passed answer is taken; a failed or silent helper means the row runs here.
O=$T/offer; mkdir "$O"; ln -sfn "$O" target/qx-away
printf '#!/bin/sh\necho "here $2"\n' > "$T/here"; chmod +x "$T/here"
row() { bash "$PUSH" row "$T/here" tight 2>&1 | tail -1; }
is "a row that nobody claimed" "here tight" "$(row)"
date +%s > "$O/tight.claim"; echo "answered there" > "$O/tight.passed"; is "a helper's answer" "answered there" "$(row)"
echo 1 > "$O/tight.claim"; is "a helper that fell silent" "here tight" "$(row)"
rm "$O/tight.passed"; date +%s > "$O/tight.claim"; touch "$O/tight.failed"; is "a row that failed there" "here tight" "$(row)"
rm -rf "$O" target/qx-away
# A common store that takes no files: the push goes on with this machine's own store, knows the red rows and the tickets that can still be read, and the common one is left as it is.
printf '#!/bin/sh\nif [ -e "%s" ]; then rm "%s"; echo no/such; else echo here; fi\n' "$T/full" "$T/full" > "$T/bin/hostname"; chmod +x "$T/bin/hostname"
before() { (cd "$QUENCH_SHARED"; find . -type f | sort | xargs cat | { if command -v sha256sum >/dev/null 2>&1; then sha256sum; else shasum -a 256; fi; }); }
mkdir -p "$QUENCH_SHARED/quench-repairs" "$QUENCH_SHARED/push-queue"; echo "14 since the test" > "$QUENCH_SHARED/quench-repairs/speed.red"; echo "Ann, since 01:00 UTC" > "$QUENCH_SHARED/quench-repairs/speed"
echo $(( $(date +%s) + 8 )) > "$QUENCH_SHARED/push-queue/1.there.1"; was=$(before)
mkdir "$T/own"; touch "$T/full"; TMPDIR=$T/own try in "a push while the common store takes no files" 14 ok
grep -q "takes no files; going on with $T/own/quench-shared" "$T/log" && grep -q "waiting in the queue" "$T/log" && [ "$was" = "$(before)" ] || { cat "$T/log"; echo "push-red: the full store was not left for the own one, or an older ticket was not seen"; exit 1; }
[ -e "$T/own/quench-shared/quench-repairs/speed.red" ] || { echo "push-red: the red rows were not carried over"; exit 1; }
TMPDIR=$T/own QUENCH_SHARED=/proc/none try in "a push without any common store" 10 ok
rm "$T/bin/hostname"; rm -f "$QUENCH_SHARED/quench-repairs"/* "$QUENCH_SHARED/push-queue"/*
# A helper runs the named rows of an offered commit that is on no branch, and stops for a check of its own machine.
mkdir -p "$T/b" && git clone -q "$T/origin" "$T/b/w" -b v2-experimental; echo new > late; git add late; git commit -qm late; at=$(git rev-parse HEAD)
O=$QUENCH_SHARED/offers/$at; mkdir -p "$O"; git bundle create -q "$O/tree" HEAD "^origin/v2-experimental"; date +%s > "$O/offer"
printf '#!/bin/sh\n[ "$1" = -eo ] && exec cat "%s"\nexec %s "$@"\n' "$T/processes" "$(command -v ps)" > "$T/bin/ps"; chmod +x "$T/bin/ps"; echo "1 qx check facts" > "$T/processes"
mkdir -p "$T/b/w/target"; (cd "$T/b/w"; bash "$PUSH" help > "$T/help.log" 2>&1 &); sleep 5; [ ! -e "$O/tight.claim" ] || { echo "push-red: a helper worked while its machine checks"; exit 1; }
: > "$T/processes"; date +%s > "$O/offer"; for i in $(seq 40); do [ -e "$O/tight.claim" ] && break; sleep 0.5; done
printf 'tight\nhot-units\n' > "$O/want"; for i in $(seq 40); do [ -e "$O/tight.passed" ] || [ -e "$O/tight.failed" ] && break; date +%s > "$O/offer"; sleep 0.5; done
[ -e "$O/tight.passed" ] || { cat "$T/help.log"; ls "$O"; echo "push-red: the helper gave no answer"; exit 1; }
kill "$(helper)"
[ ! -e "$O/hot-units.passed" ] || { echo "push-red: the helper ran a row that stays at home"; exit 1; }
echo "push-red: ok"
