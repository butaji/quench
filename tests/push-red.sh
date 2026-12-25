#!/usr/bin/env bash
# push.sh and rows that are red on the branch, in a throw-away repository with a check that measures what the test says.
set -euo pipefail
PUSH=$(cd "$(dirname "$0")/.." && pwd)/push.sh
T=$(mktemp -d); helper() { sed -n 's/.*(process \([0-9]*\)).*/\1/p' "$T/help.log" 2>/dev/null; }; trap 'kill $(helper) 2>/dev/null; rm -rf "$T"' EXIT
export HOME=$T QUENCH_SHARED=$T/shared PATH=$T/bin:$PATH
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
mkdir "$T/bin"; printf '#!/bin/sh\nmkdir -p target/release && ln -sfn ../../qx target/release/qx\n' > "$T/bin/cargo"
git init -q --bare "$T/origin"; git clone -q "$T/origin" "$T/a" 2>/dev/null; cd "$T/a"; git checkout -q -b v2-experimental
mkdir -p qc/qx tests target/release; echo target > .gitignore; echo '((speed 10))' > qc/qx/quench-limits.qc; echo > tests/push-262.txt
# The tree's own files say what the check measures: "speed" a number, "answer" ok or wrong.
cat > qx <<'Q'
#!/bin/sh
[ "$1" = show ] && exit 0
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
try in "a push that repairs the row" 10 ok; is "a repaired row is unlisted" none "$(red)"
try out "the row turned red again" 12 ok
# An open purity step is a failure, above zero, also when the pushed tip has the same count (user 12-25 00:45).
rm -f "$QUENCH_SHARED/quench-repairs/open-lua.red"
try out "one open step" 10 ok 1
echo 1 > open; git commit -qam "open step past the script"; git push -q origin v2-experimental
try out "an open step that the tip has too" 10 ok 1
is "nothing is listed for an open step" none "$(cut -d' ' -f1 "$QUENCH_SHARED/quench-repairs/open-lua.red" 2>/dev/null || echo none)"
try in "no open steps" 10 ok 0

try out "open steps after none" 10 ok 1
# A submodule that a commit turned into a link to another tree's folder.
printf '[submodule "data"]\n\tpath = data\n\turl = ../data\n' > .gitmodules; git add .gitmodules; git update-index --add --cacheinfo "160000,$(git rev-parse HEAD),data"; mkdir data
git commit -qm submodule; bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q; is "a submodule is pushed" "$(git rev-parse HEAD)" "$(git rev-parse origin/v2-experimental)"
rmdir data; ln -s /elsewhere data; git commit -qam "a link"; bash "$PUSH" > "$T/log" 2>&1 || true; git fetch -q
is "a link in a submodule's place" "$(git rev-parse HEAD^)" "$(git rev-parse origin/v2-experimental)"; grep -q "no submodule any more in this commit: data" "$T/log" || { cat "$T/log"; exit 1; }
git reset -q --hard HEAD^; git rm -q --cached data; git rm -qf .gitmodules; git commit -qm "no submodule"; git push -q origin HEAD:v2-experimental
# A row of the running check that another machine claimed: its passed answer is taken; a failed or silent helper means the row runs here.
O=$T/offer; mkdir "$O"; ln -sfn "$O" target/qx-away
printf '#!/bin/sh\necho "here $2"\n' > "$T/here"; chmod +x "$T/here"
row() { bash "$PUSH" row "$T/here" tight 2>&1 | tail -1; }
is "a row that nobody claimed" "here tight" "$(row)"
date +%s > "$O/tight.claim"; echo "answered there" > "$O/tight.passed"; is "a helper's answer" "answered there" "$(row)"
echo 1 > "$O/tight.claim"; is "a helper that fell silent" "here tight" "$(row)"
rm "$O/tight.passed"; date +%s > "$O/tight.claim"; touch "$O/tight.failed"; is "a row that failed there" "here tight" "$(row)"
rm -rf "$O" target/qx-away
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
