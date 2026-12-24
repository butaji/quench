#!/bin/sh
# Run by the smoke checks: packages of many ES modules, and Unicode, Intl and time zone data, all outside the repository.
set -e
Q=$(cd "$(dirname "$0")/.." && pwd)/target
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT; cd "$D"
P=node_modules/many; mkdir -p $P/lib/sub $P/real; i=0; X=
while [ $i -lt 300 ]; do
  echo "import { base } from '../util.js'; import { count } from \"./../state.js\"; export const f$i = (x) => base(x) + count - $i;" > $P/lib/sub/f$i.js
  echo "export * from './lib/sub/f$i.js';" >> $P/index.js; X="$X, \"./x$i\": { \"import\": \"./lib/sub/f$i.js\" }"; i=$((i + 1))
done
echo "{ \"name\": \"many\", \"type\": \"module\", \"exports\": { \".\": \"./index.js\"$X } }" > $P/package.json
echo "export function base(x) { return x * 2; }" > $P/lib/util.js
echo "export let count = 0; export const tick = () => ++count;" > $P/lib/state.js
echo "export { count, tick } from './lib/state.js'; export { count as total } from './linked.js';" >> $P/index.js
echo "export const kind = 'real'; export { count } from '../lib/state.js';" > $P/real/linked.js; ln -s real/linked.js $P/linked.js
cat > main.mjs <<'J'
import * as many from 'many'; import { f7, f299, count, tick, total } from 'many'; import { f7 as again } from 'many/x7'; import './cycle-a.mjs';
let sum = 0; for (let i = 0; i < 1000; i++) sum += f7(i) - f299(i); tick(); tick();
if (sum !== 292000 || count !== 2 || total !== 2 || many.count !== 2 || again !== f7 || Object.keys(many).length !== 303) throw new Error([sum, count, total, Object.keys(many).length].join());
if (await import('./none.mjs').catch((e) => e.code) !== 'ERR_MODULE_NOT_FOUND') throw new Error('found none.mjs');
console.log('many modules ok');
J
echo "import { b } from './cycle-b.mjs'; export const a = 1; if (b() !== 1) throw new Error('cycle');" > cycle-a.mjs
echo "import { a } from './cycle-a.mjs'; let early; try { early = a; } catch (e) { early = e.name; } if (early !== 'ReferenceError') throw new Error('early ' + early); export const b = () => a;" > cycle-b.mjs
cat > data.js <<'J'
const big = new Uint8Array(70000).fill(97); big.set(new Uint8ClampedArray([1, 2, 3]), 5); big.set(big.subarray(4, 8), 5);
const json = JSON.parse('{"a\\nb\\u00e9":"x\\ty","\\u0065mpty":"","é":"\\ud83d\\ude00!"}');
const got = ['é'.normalize('NFD').length, 'straße'.toUpperCase(), /\p{Script=Greek}/u.test('ω'), /^\p{RGI_Emoji}$/v.test('👨‍👩‍👧'), new Intl.NumberFormat('de').format(1234.5), new Date(0).toLocaleString('en-US', { timeZone: 'America/New_York' }).replace(/\s/g, ' '),
  new Intl.DateTimeFormat('en', { calendar: 'buddhist', timeZone: 'UTC' }).format(new Date(0)), ['b', 'c', 'a'].sort(new Intl.Collator('de').compare).join(''), big.subarray(3, 10).join(), JSON.stringify(json)].join('|');
const want = '2|STRASSE|true|true|1.234,5|12/31/1969, 7:00:00 PM|1/1/2513 BE|abc|97,97,97,1,2,3,97|{"a\\nbé":"x\\ty","empty":"","é":"😀!"}';
console.log(got === want ? 'own data ok' : got);
J
timeout 20 "$Q/quench-dev" main.mjs && "$Q/quench-dev" data.js && "$Q/quench-dev" --no-jit data.js
# A plain file that only the CommonJS wrapper refuses is a module: it declares one of the wrapper's names, or awaits at its top.
kind() { printf '%s\n' "$1" > plain.js; got=$("$Q/quench-dev" plain.js 2>&1 | grep -m1 -o "^$2\|SyntaxError\|ReferenceError" || true); [ "$got" = "$2" ] || { echo "plain file: $1: $got, not $2"; exit 1; }; }
kind 'let module = {}; console.log(typeof this, typeof require)' 'undefined undefined'
kind 'const c = 1, exports = 2; console.log(typeof this)' undefined
kind 'let module = 1; await 1; console.log(typeof this)' undefined
kind 'var module = 1; console.log(typeof this)' object
kind 'async function f() { await 1 } console.log(typeof this, typeof require)' 'object function'
kind 'let module = {}; require("fs")' ReferenceError
kind 'let module = {}; let module = 2' SyntaxError
kind 'let module = 1; return 3' SyntaxError
echo 'plain files ok'
# A forked process gets messages and an open socket; a native addon calls JS back, throws, and works on a thread.
cat > fork.js <<'J'
const net = require('net'), cp = require('child_process');
if (process.argv[2]) process.on('message', (m, socket) => { socket.end(m.text); process.disconnect(); });
else net.createServer({ pauseOnConnect: true }, function (s) { this.close(); const c = cp.fork(__filename, ['child']); c.send({ text: 'passed' }, s); c.on('exit', (code) => { if (code) throw new Error('fork ' + code); }); })
  .listen(0, function () { let got = ''; net.connect(this.address().port).on('data', (d) => got += d).on('end', () => { if (got !== 'passed') throw new Error('fork got ' + got); console.log('fork ok'); }); });
J
"$Q/quench-dev" fork.js
cat > addon.c <<'C'
#include <stddef.h>
typedef void *P; typedef struct { P env, done, work; int in, out; } Job; static Job job;
int napi_get_cb_info(P, P, size_t *, P *, P *, P *), napi_call_function(P, P, P, size_t, const P *, P *), napi_create_double(P, double, P *), napi_get_value_int32(P, P, int *), napi_create_string_utf8(P, const char *, size_t, P *), napi_throw_error(P, const char *, const char *), napi_create_function(P, const char *, size_t, P, P, P *), napi_set_named_property(P, P, const char *, P), napi_create_promise(P, P *, P *), napi_resolve_deferred(P, P, P), napi_create_async_work(P, P, P, P, P, P, P *), napi_queue_async_work(P, P), napi_delete_async_work(P, P);
static P twice(P env, P info) { size_t n = 1; P f, self, x, r = 0; napi_get_cb_info(env, info, &n, &f, &self, 0); napi_create_double(env, 1.5, &x); if (!napi_call_function(env, self, f, 1, &x, &r)) napi_call_function(env, self, f, 1, &r, &r); return r; }
static P fail(P env, P info) { napi_throw_error(env, "E_ADDON", "from C"); return 0; }
static void square(P env, P d) { Job *j = d; j->out = j->in * j->in; }
static void done(P env, int status, P d) { Job *j = d; P v; napi_create_double(env, j->out, &v); napi_resolve_deferred(env, j->done, v); napi_delete_async_work(env, j->work); }
static P later(P env, P info) { size_t n = 1; P x, p, name; napi_get_cb_info(env, info, &n, &x, 0, 0); napi_get_value_int32(env, x, &job.in); napi_create_promise(env, &job.done, &p); napi_create_string_utf8(env, "square", 6, &name); napi_create_async_work(env, 0, name, square, done, &job, &job.work); napi_queue_async_work(env, job.work); return p; }
P napi_register_module_v1(P env, P exports) { P f; napi_create_function(env, "twice", 5, twice, 0, &f); napi_set_named_property(env, exports, "twice", f); napi_create_function(env, "fail", 4, fail, 0, &f); napi_set_named_property(env, exports, "fail", f); napi_create_function(env, "later", 5, later, 0, &f); napi_set_named_property(env, exports, "later", f); return exports; }
C
cc -shared -fPIC -w addon.c -o addon.node
cat > addon.js <<'J'
const a = require('./addon.node'), why = (f) => { try { return f(); } catch (e) { return e.code ?? e.message; } };
a.later(12).then((n) => { const got = [a.twice((x) => x * 2), why(a.fail), why(() => a.twice(() => { throw new Error('from JS'); })), n].join(); if (got !== '6,E_ADDON,from JS,144') throw new Error('addon ' + got); console.log('addon ok'); });
J
"$Q/quench-dev" addon.js
