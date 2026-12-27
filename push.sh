#!/usr/bin/env bash
# The one way to push to v2-minimal: bash push.sh, in your worktree, everything committed.
# It joins the tip, builds, and pushes only if the sources pass qx's checks and every Lua program gives the right result.
set -euo pipefail
B=v2-minimal
cd "$(git rev-parse --show-toplevel)"
[ -z "$(git status --porcelain --untracked-files=no | grep -v '^ T ')" ] || { echo "push: uncommitted changes"; exit 1; }
git fetch -q origin "$B"
git merge -q --no-edit "origin/$B" || { git merge --abort; echo "push: merge conflict, nothing pushed"; exit 1; }
cargo build --release --quiet
QX=target/release/qx
$QX lint limits
$QX show zero > target/push-zero.log 2>&1 || { tail -n 20 target/push-zero.log; exit 1; }
$QX show copies
git diff --quiet || { echo "push: a limit went down; commit it and start again"; exit 1; }
$QX build target/quench
sh tests/results.sh target/quench
git push -q origin "HEAD:$B"
echo "push: done $(git rev-parse --short HEAD)"
