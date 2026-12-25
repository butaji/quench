#!/bin/sh
# Run by the smoke checks: a program started by a relative path from a folder other than the build's. The folder, environment, arguments and process numbers are those of the run, not of the build.
B=${1:-$PWD/target/quench-dev}; D=$(mktemp -d) && D=$(cd "$D" && pwd -P) && mkdir "$D/in" || exit 1; trap 'rm -rf "$D"' EXIT
echo 'module.exports = "beside";' > "$D/in/beside.js"
cat > "$D/in/body" <<'J'
const { FOLDER } = process.env, same = assert.strictEqual;
same(process.cwd(), FOLDER); same(path.resolve('x'), FOLDER + '/x'); same(beside, 'beside');
same(process.argv.slice(1).join(), path.dirname(process.argv[1]) + '/start' + path.extname(process.argv[1]) + ',a b');
same(process.pid, +fs.readlinkSync('/proc/self')); same(process.ppid, +/PPid:\s+(\d+)/.exec(fs.readFileSync('/proc/self/status', 'utf8'))[1]);
process.chdir('/'); same(process.cwd(), '/');
J
{ echo "const assert = require('assert'), fs = require('fs'), path = require('path'), beside = require('./beside');"; cat "$D/in/body"; } > "$D/in/start.js"
{ echo "import assert from 'assert'; import fs from 'fs'; import path from 'path'; import beside from './beside.js';"; cat "$D/in/body"; } > "$D/in/start.mjs"
for m in '' --no-jit; do for p in in:start.js in:./start.js in:start.mjs .:in/start.js .:in/start.mjs; do
  (cd "$D/${p%%:*}" && FOLDER=$(pwd -P) "$B" $m "${p#*:}" 'a b') || { echo "wrong: $m $p"; exit 1; }
done; done
echo other folder ok
