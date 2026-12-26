#!/usr/bin/env bash
# push.sh in a throw-away repository, with a qx that answers what the test says.
set -euo pipefail
PUSH=$(cd "$(dirname "$0")/.." && pwd)/push.sh
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
export HOME=$T QUENCH_SHARED=$T/shared PATH=$T/bin:$PATH
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
mkdir "$T/bin"; printf '#!/bin/sh\nmkdir -p target/release && ln -sfn ../../qx target/release/qx\n' > "$T/bin/cargo"
git init -q --bare "$T/origin"; git clone -q "$T/origin" "$T/a" 2>/dev/null; cd "$T/a"; git checkout -q -b v2-experimental
mkdir -p qc/qx tests target/release; echo target > .gitignore; echo '((speed 10))' > qc/qx/quench-limits.qc; echo > tests/push-262.txt
# "types" and "copies" end as their files say; a round measures "speed" and writes a lower count.
cat > qx <<'Q'
#!/bin/sh
case "$1 $2" in
  "show zero") [ "$(cat types)" != slow ] || exec sleep 9; [ "$(cat types)" = ok ] || { echo "a.qc:1: FAIL untyped"; exit 1; };;
  "check copies") [ "$(cat copies)" = ok ] || { echo "law written-twice FAIL 1 > 0"; exit 1; };;
  "check round") n=$(cat speed); w=$(sed 's/((speed \([0-9]*\).*/\1/' qc/qx/quench-limits.qc)
    if [ "$n" -gt "$w" ]; then printf 'failed since %s\n  law speed FAIL\n' "$3" > target/qx-rounds/hot; echo "row hot failed"; exit 1; fi
    echo "passed since $3" > target/qx-rounds/hot; echo "((speed $n))" > qc/qx/quench-limits.qc;;
esac
Q
chmod +x qx "$T/bin/cargo"; ln -s ../../qx target/release/qx
echo 10 > speed; echo ok > types; echo ok > copies; git add -A; git commit -qm start; git push -q origin v2-experimental
wrong() { cat "$T/log"; echo "push-red: $1"; exit 1; }
is() { [ "$2" = "$3" ] || wrong "$1: wanted $2, got $3"; }
said() { grep -q "$2" "$T/log" || wrong "$1: nothing says $2"; }
limit() { git show origin/v2-experimental:qc/qx/quench-limits.qc | tr -s '\n ' ' ' | sed 's/ $//'; }
n=0
push() { bash "${RUN:-$PUSH}" "$@" > "$T/log" 2>&1 || true; git fetch -q; }
try() { # WANT NAME TYPES COPIES SPEED: push a change and compare with "in" or "out"
  n=$((n+1)); echo "$3" > types; echo "$4" > copies; echo "$5" > speed; echo $n > change; git add -A; git commit -qm "change $n"
  local at; at=$(git rev-parse HEAD); push; is "$2" "$1" "$(git merge-base --is-ancestor "$at" origin/v2-experimental && echo in || echo out)"
}
try out "a place without a type" wrong ok 10; said "a place without a type" "a.qc:1: FAIL untyped"
try out "something written twice" ok twice 10
try in "a right push" ok ok 10; is "its row passed" "passed since $(git rev-parse --short HEAD)" "$(cat target/qx-rounds/hot)"
try in "a push that makes a row slower: the round after it finds that" ok ok 12; said "a red row" "push: hot failed since $(git rev-parse --short HEAD): nobody repairs it"
is "the limit stays" "((speed 10))" "$(limit)"
push repairing hot Ann; push round; said "who repairs it" "push: hot failed.*: Ann, since"
try in "a push that repairs it, and measures less" ok ok 9; is "the lower count goes out" "((speed 9))" "$(limit)"; [ ! -e target/qx-rounds/hot.who ] || wrong "the repaired row is still taken"
# What a push waits for ends within its time, whatever the tree does.
sed 's/^readonly GATE_END=.*/readonly GATE_END=2/' "$PUSH" > "$T/push.sh"; RUN=$T/push.sh try out "a check that takes too long" slow ok 9; said "a check that takes too long" "stopped at the gate deadline"
git reset -q --hard origin/v2-experimental
# Limits: nobody raises one, the join keeps the tip's, and the user may allow a rise once.
echo '((speed 9) (loop.js 5))' > qc/qx/quench-limits.qc; git commit -qam "a new limit"; git push -q origin v2-experimental
sed 's|echo "((speed $n))" > qc/qx/quench-limits.qc|:|' qx > qx.tmp && mv qx.tmp qx && chmod +x qx; git commit -qam "a round that measures nothing"; git push -q origin v2-experimental
rise() { echo "((speed 9) (loop.js $1))" > qc/qx/quench-limits.qc; }
rise 8; try out "a limit that nobody allowed to rise" ok ok 9; said "a limit that rose" "a limit rose"
sed 's/^ALLOWED=.*/ALLOWED="loop.js 5 9"/' "$PUSH" > "$T/push.sh"; export RUN=$T/push.sh
rise 10; try out "a limit above what was allowed" ok ok 9
git reset -q --hard origin/v2-experimental; git branch -q rising; echo again > here; git add -A; git commit -qm again; git push -q origin v2-experimental; git checkout -q rising; rise 8; git commit -qam rise
push; is "the joined tree holds the allowed limit" "((speed 9) (loop.js 8))" "$(limit)"; is "the join holds the tip" again "$(git show origin/v2-experimental:here)"
git checkout -q v2-experimental; git reset -q --hard origin/v2-experimental; rise 9; try out "a second rise of the same limit" ok ok 9; unset RUN
# A count of 0 in a hot-units row measured nothing: the last real number stands.
git reset -q --hard origin/v2-experimental; counted() { echo "((speed 9) (loop.js 8) (hot-units-a.js $1))" > qc/qx/quench-limits.qc; }
counted 7; git commit -qam "a real count"; counted 0; git commit -qam "a false count"; git push -q origin v2-experimental
counted 8; try out "a limit above the last real count" ok ok 9
counted 7; try in "the last real count put back in place of a false 0" ok ok 9
# A submodule that a commit turned into a link to another tree's folder.
printf '[submodule "data"]\n\tpath = data\n\turl = ../data\n' > .gitmodules; git add .gitmodules; git update-index --add --cacheinfo "160000,$(git rev-parse HEAD),data"; mkdir data
git commit -qm submodule; push; is "a submodule is pushed" "$(git rev-parse HEAD)" "$(git rev-parse origin/v2-experimental)"
rmdir data; ln -s /elsewhere data; git commit -qam "a link"; push
is "a link in a submodule's place" "$(git rev-parse HEAD^)" "$(git rev-parse origin/v2-experimental)"; said "a link" "no submodule any more in this commit: data"
git reset -q --hard HEAD^; git rm -q --cached data; git rm -qf .gitmodules; git commit -qm "no submodule"; git push -q origin HEAD:v2-experimental
# A common store that takes no files: the push goes on with this machine's own.
mkdir "$T/own"; TMPDIR=$T/own QUENCH_SHARED=/proc/none try in "a push without any common store" ok ok 9; said "no common store" "takes no files; going on with $T/own/quench-shared"
echo "push-red: ok"
