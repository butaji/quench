#!/usr/bin/env bash
# The one way to push to v2-minimal: bash push.sh, everything committed.
# It joins the tip and pushes only if all that is built so far works. tests/run.sh says what that is; it only grows.
set -euo pipefail
B=v2-minimal
cd "$(git rev-parse --show-toplevel)"
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "push: uncommitted changes"; exit 1; }
git fetch -q origin "$B"
git merge -q --no-edit "origin/$B" || { git merge --abort; echo "push: merge conflict, nothing pushed"; exit 1; }
[ ! -e tests/run.sh ] || sh tests/run.sh
git push -q origin "HEAD:$B"
echo "push: done $(git rev-parse --short HEAD)"
