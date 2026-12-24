#!/usr/bin/env bash
# push.sh and rows that are red on the branch, in a throw-away repository with a check that measures what the test says.
set -euo pipefail
PUSH=$(cd "$(dirname "$0")/.." && pwd)/push.sh
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
export HOME=$T QUENCH_SHARED=$T/shared PATH=$T/bin:$PATH
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
mkdir "$T/bin"; printf '#!/bin/sh\n' > "$T/bin/cargo"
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
[ -z "$bad" ] && { echo "check: PASS"; exit 0; }
echo "check: FAIL in$bad"; exit 1
Q
chmod +x qx "$T/bin/cargo"; ln -s ../../qx target/release/qx
echo 10 > speed; echo ok > answer; git add -A; git commit -qm start; git push -q origin v2-experimental
n=0
try() { # WANT NAME SPEED ANSWER: push a change and compare with "in" or "out"
  n=$((n+1)); echo "$3" > speed; echo "$4" > answer; echo $n > change; git add -A; git commit -qm "change $n"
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
try out "a red row that is not listed" 14 ok
echo "14 since the push of joined" > "$QUENCH_SHARED/quench-repairs/speed.red"
try in "a push that is not worse" 14 ok
grep -q "red on v2-experimental: speed at 14.*nobody repairs it" "$T/log" || { cat "$T/log"; echo "push-red: the red row was not named"; exit 1; }
try out "a second push that makes the red row worse" 15 ok
try in "a push that is better, still red" 12 ok; is "the lowest value is kept" 12 "$(red)"
try out "a push above the lowest value" 13 ok
try out "a wrong answer beside a red row" 12 wrong
is "the limit stays" "((speed 10))" "$(cat qc/qx/quench-limits.qc)"
try in "a push that repairs the row" 10 ok; is "a repaired row is unlisted" none "$(red)"
try out "the row turned red again" 12 ok
echo "push-red: ok"
