#!/bin/sh
# Called in the runtime job's temporary directory.
set -eu
cli=$1
run_cli() {
    "$cli" --js "$@"
}
failure() {
    expected=$1
    shift
    status=0
    run_cli "$@" 2>err || status=$?
    test "$status" = "$expected"
}
# A rejected promise is reported after successful evaluation. An actual
# throw, setup error, module failure or explicit exit remains distinct.
echo 'Promise.reject(new TypeError("pending"));' > rejected.js
failure 5 rejected.js
grep -q 'TypeError: pending' err
echo 'let p = Promise.reject(1); Promise.resolve().then(() => p.catch(() => {}));' > late.js
run_cli late.js
failure 1 --preload rejected.js late.js
failure 1 --module rejected.js
echo 'await Promise.reject(new TypeError("module"));' > module.js
failure 4 --module module.js
echo 'Promise.reject(1); throw new RangeError("synchronous");' > abrupt.js
failure 4 abrupt.js
grep -qx 'js: abrupt.js: runtime RangeError' err
echo 'process.exit(5);' > exit.js
failure 96 exit.js
echo 'process.exitCode = 5; Promise.reject(1);' > exit.js
failure 96 exit.js
echo 'print(scriptArgs.length, scriptArgs[0], scriptArgs[1]);' > args.js
test "$(run_cli args.js one two)" = '3 args.js one'
cat > main.js <<'JS'
function add(x) { return y => x + y; }
class Sum {
  constructor() { this.n = 0; }
  next(x) { this.n = add(this.n)(x); }
}
const sum = new Sum();
for (const n of [1, 2, 3]) sum.next(n);
try { throw new TypeError(); } catch (e) {
  if (!(e instanceof TypeError)) throw e;
}
console.log(sum.n);
JS
test "$(run_cli main.js)" = 6
echo 'let a = 13; var b = 3; function inc(x) { return x + 1; }' > pre.js
echo '"use strict"; console.log(a + inc(eval("b")));' > case.js
test "$(run_cli --preload pre.js case.js)" = 17
echo 'let = ;' > bad.js
echo 'throw new TypeError("uncaught");' > fail.js
failure 2 --preload bad.js case.js
grep -q '^js: bad.js: SyntaxError: .' err
failure 1 --preload fail.js case.js
grep -q 'TypeError: uncaught' err
echo 'const a=[]; [1].forEach(x=>a.push(x)); console.log(Math.max(a[0], 0), "a.b".includes("."));' > dotted.js
test "$(run_cli dotted.js)" = '1 true'
mkdir nested
echo 'export const n = 22;' > nested/dep.js
echo 'import {n} from "./dep.js"; console.log(n + a);' > nested/entry.js
test "$(run_cli --preload pre.js --module nested/entry.js)" = 35
echo 'import "/nested/dep.js";' > absolute.js
failure 96 --module absolute.js
# Resolution misses reject through JS. Validate the promises themselves,
# including a non-string specifier and a missing bare package.
cat > nested/dynamic.js <<'JS'
Promise.all(['', './missing', 'unknown-package.js', import('./dep.js'), './missing.js']
  .map(spec => import(spec).then(
    () => false, error => error instanceof TypeError
  ))).then(results => print(results.join(',')));
JS
test "$(run_cli nested/dynamic.js)" = true,true,true,true,true
echo 'import {n} from "../nested/dep.js"; print(n);' > nested/inside.mjs
test "$(run_cli --module nested/inside.mjs)" = 22
echo 'import "../../dep.js";' > nested/outside.mjs
failure 96 --module nested/outside.mjs
echo 'import "./absent";' > nested/absent.mjs
failure 3 --module nested/absent.mjs
grep -qx 'js: nested/absent.mjs: resolution TypeError' err
# A forged message or name cannot change the exception type or phase.
echo 'import {missing} from "./dep.js";' > nested/missing.js
failure 3 --module nested/missing.js
grep -qx 'js: nested/missing.js: resolution SyntaxError' err
echo 'throw new SyntaxError("eval");' > nested/thrown.js
failure 4 --module nested/thrown.js
grep -qx 'js: nested/thrown.js: runtime SyntaxError' err
echo 'let e = new RangeError(); e.name = "TypeError"; throw e;' > renamed.js
failure 4 renamed.js
grep -qx 'js: renamed.js: runtime RangeError' err
echo 'throw {name:"TypeError"};' > forged.js
failure 1 forged.js
echo 'throw "TypeError";' > forged.js
failure 1 forged.js
echo 'function CustomException() {}' > classes.js
echo 'throw new CustomException();' > raised.js
failure 4 --preload classes.js raised.js
grep -qx 'js: raised.js: runtime CustomException' err
echo 'CustomException = function CustomException() {}; throw new CustomException();' > forged.js
failure 1 --preload classes.js forged.js
# The upstream shell shares the realm and drains queued jobs before returning.
echo 'function report(x) { print("resolved", x); }' > host.js
echo 'Promise.resolve(42).then(report);' > job.js
test "$(run_cli --preload host.js job.js)" = 'resolved 42'
# Dictionary keys must distinguish integer zero, missing entries and symbols.
echo 'const o = Object.create({length:2}); o[0]=12; o[1]=11;
print(o.length, o[8], o[Symbol.iterator], new Float64Array(o).length);' > keys.js
test "$(run_cli keys.js)" = '2 undefined undefined 2'
# Cross native frames and nested exception handlers. A completed generator
# releases its stack, so this exceeds the live-stack limit without failing.
cat > suspended.js <<'JS'
const seen = [];
function* inner() {
  try { yield 3; yield 4; }
  finally { seen.push("closed"); }
}
function* gen() {
  try {
    seen.push(yield 1);
    try { yield 2; } catch (e) { seen.push(e.message); }
    yield* inner();
  } finally { seen.push("done"); }
}
const g = gen();
if (g.next().value !== 1 || g.next(11).value !== 2 ||
    g.throw(Error("caught")).value !== 3 || g.return(7).value !== 7)
  throw Error("resume");
for (let i = 0; i < 300; i++) {
  const it = inner();
  it.next();
  it.return();
  seen.pop();
}
print(seen.join(","));
JS
test "$(run_cli suspended.js)" = "11,caught,closed,done"
cat > awaited.mjs <<'JS'
async function value() {
  try { await Promise.reject(new RangeError()); }
  catch (e) { if (e instanceof RangeError) return await Promise.resolve(42); }
}
print(await value());
JS
test "$(run_cli --module awaited.mjs)" = 42
# Check byte-width boundaries, lone surrogates, pair grouping across calls,
# and JS argument validation before the imported byte accumulator runs.
cat > points.js <<'JS'
function check(b) { if (!b) throw Error("WTF-8 mismatch"); }
const x = [0,127,128,0x7ff,0x800,0xd7ff,0xd800,0x20,0xdfff,0xffff,0x10000,0x10ffff,0xdbff,0xdfff];
const y = String.fromCodePoint(...x);
const z = [0,127,128,0x7ff,0x800,0xd7ff,0xd800,0x20,0xdfff,0xffff,0xd800,0xdc00,0xdbff,0xdfff,0xdbff,0xdfff];
check(y.length===z.length);
for(let i=0;i<z.length;i++)check(y.charCodeAt(i)===z[i]);
check(y.codePointAt(10)===0x10000);
check(y.codePointAt(12)===0x10ffff);
check(y.codePointAt(14)===0x10ffff);
let p=String.fromCodePoint(0xdc00,0xd800,0xd800,0xdc00,0xdbff);
check(p.length===5 && p.codePointAt(0)===0xdc00 && p.codePointAt(1)===0xd800 && p.codePointAt(2)===0x10000 && p.codePointAt(4)===0xdbff);
for(const c of [-1,0x110000,NaN,Infinity,-Infinity,1.1]) {
  let bad=false;try {String.fromCodePoint(1,2,c,4)}catch(e){bad=e instanceof RangeError;}
  check(bad);
}
let a=[];for(let i=0;i<10000;++i) a[i]=i===9999?0xd800:0x10ffff;
let s=String.fromCodePoint.apply(null,a)+String.fromCodePoint(0xdc00,0x7f);
check(s.length===20001 && s.codePointAt(19998)===0x10000 && s.charCodeAt(20000)===127);
print("OK");
JS
test "$(run_cli points.js)" = OK
# Raw key identity leaves JS strict equality, SameValue and SameValueZero distinct.
cat > equality.js <<'JS'
const a = NaN, b = 0/0, n = -0;
const keys = [a,b,n,0,1,true,false,undefined,null,{},{},Symbol("x"),Symbol("x"),1n,"1",function(){}];
const m = new Map();
for (let i = 0; i < keys.length; i++) m.set(keys[i], i);
print(m.size, keys.map(k => m.get(k)).join(","));
print(a === a, a === b, Object.is(a,b), Object.is(n,0), n === 0);
JS
test "$(run_cli equality.js)" = '14 1,1,3,3,4,5,6,7,8,9,10,11,12,13,14,15
false false true false true'
cat > decimal.js <<'JS'
function same(x, y) { if (!Object.is(x,y)) throw new Error(x+" vs "+y); }
for (const [s,n] of [["-0",-0],["+0",0],["+1.25",1.25],["-.5",-.5],["+.5",.5],
                     ["-1234.500e-003",-1.2345],["-0e9",-0],["-9007199254740991",-9007199254740991]]) {
  same(Number(s),n);
  same(parseFloat(s),n);
}
for (const s of ["+", "-", "+.", "-.", "--1", "++1", "-+1", "-1e", "-1e-"]) same(Number(s),NaN);
same(JSON.parse("-0"),-0);
same(JSON.parse("-1234.500e-003"),-1.2345);
for (const s of ["+0","-.5","-1.","-01","-1e","-1e-"]) {
  try { JSON.parse(s); throw new Error(s); }
  catch(e) { if (!(e instanceof SyntaxError)) throw e; }
}
JS
run_cli decimal.js
# Explicit text imports support extensionless inputs under the module root.
printf 'sample' >nested/content
echo 'import s from "./content" with {type:"text"}; print(s);' >nested/text.js
test "$(run_cli --module nested/text.js)" = sample
echo 'import "./content";' >nested/plain.js
failure 96 --module nested/plain.js
ln -s content nested/link
echo 'import s from "./link" with {type:"text"}; print(s);' >nested/link.js
failure 96 --module nested/link.js
# The worker receives a real shared buffer and may wait even when the main
# agent cannot. No harness or globalThis forces worker builtins into scope.
cat > agents.js <<'JS'
const host = $262.agent, view = new Int32Array(new SharedArrayBuffer(8));
host.setCanBlock(false);
try { Atomics.wait(view, 0, 0, 0); throw Error("unexpected wait"); }
catch (e) { if (!(e instanceof TypeError)) throw e; }
host.start(`
  $262.agent.receiveBroadcast((sab, id) => {
    const a = new Int32Array(sab);
    Atomics.store(a, 1, id);
    $262.agent.report(Atomics.wait(a, 0, 0, 1000));
    $262.agent.leaving();
  });
`);
host.broadcast(view.buffer, 42);
for (let i = 0; i < 20 && Atomics.load(view, 1) !== 42; ++i) host.tryYield();
host.tryYield();
if (Atomics.load(view, 1) !== 42 || Atomics.notify(view, 0, 1) !== 1) throw Error("agent");
if (host.getReport() !== "ok" || host.getReport() !== null) throw Error("report");
host.setCanBlock(true);
if (Atomics.wait(view, 0, 0, 0) !== "timed-out") throw Error("main");
const start = host.monotonicNow();
Atomics.waitAsync(view, 0, 0, 10).value.then(v => print(v, host.monotonicNow() - start >= 10));
JS
test "$(run_cli agents.js)" = 'timed-out true'
echo 'setTimeout(() => print("timer"), 5);' > timer.js
test "$(run_cli timer.js)" = timer
echo 'setTimeout(() => print("error"), 60000);' > long.js
failure 96 long.js
grep -q 'timer outside' err
# Coalescing applies only to adjacent identical inert statements in a list.
cat > statements.js <<'JS'
function check(source, expected) {
  if (eval(source) !== expected) throw Error(source.slice(0, 60));
}
function syntax(source) {
  try { eval(source); } catch(e) { if (e instanceof SyntaxError) return; throw e; }
  throw Error(source);
}
check("42;" + "{/*note*/}".repeat(850000) + ";;;", 42);
check("let a=0;{a++}{a++};a;", 2);
check("let a=1; {let a=2;} {let a=2;} a;", 1);
check("{}{} 'use strict'; with({x:3}) x;", 3);
check(";;;'use strict'; with({x:4}) x;", 4);
check("l:{ {}{} break l; } 7;", 7);
check("let z=0; {}{};z\n++z; z", 1);
check("function f(){ {}{} return\n{}{} +1; } f()", undefined);
check("function f(){ {}{} return 6; } f.toString()", "function f(){ {}{} return 6; }");
check("1;{\n}{\n} // rest\n9", 9);
syntax("1;{}{}-->close\n2");
syntax("'use strict';{}{} with({x:4}) x;");
syntax("if(false){}{}else {}");
syntax("l:{}{} break l;");
syntax("let a=1;{}{} let a=2;");
syntax("1;{}{}{");
syntax("1;{}{} }");
syntax("1;{}{} /*unterminated");
{}{}<!-- open
{}{}
-->close
JS
run_cli statements.js
cat > finalizers.js <<'JS'
const target = {}, token = {}, ref = new WeakRef(target);
const reg = new FinalizationRegistry(() => { throw Error("live target"); });
reg.register(target, 1, token);
reg.register(target, 2, token);
if (ref.deref() !== target || !reg.unregister(token) || reg.unregister(token)) throw Error("weak");
JS
run_cli finalizers.js
echo '$262.gc();' > force.js
failure 4 force.js
grep -qx 'js: force.js: runtime TypeError' err
echo 'try { $262.gc(); } catch (e) { print(e instanceof TypeError, e.message); }' > caught.js
test "$(run_cli caught.js)" = 'true Garbage collection is unavailable'
