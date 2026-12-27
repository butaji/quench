#!/usr/bin/env bash
set -eu
cd "$(git rev-parse --show-toplevel)"
git push origin HEAD:v2-minimal
