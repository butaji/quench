// Functions and loops on numbers alone run on doubles with no kind tests (qc/kernel/js-number.qc).
// Expected lines are what Node prints. A script that names Object, String or Error, or makes an object, is left
// to the general path, so this one does not.
let failed = 0;
function show(x) { return x === 0 && 1 / x < 0 ? "-0" : "" + x; }
function is(name, got, want) { const g = got.map(show).join(" "); if (g !== want) { failed++; console.log(name + ": " + g + " is not " + want); } }

function le(a, b) { return a <= b ? 1 : 0; }
function nle(a, b) { return !(a <= b) ? 1 : 0; }
function ge(a, b) { return a >= b ? 1 : 0; }
function ne(a, b) { return a !== b ? 1 : 0; }
is("nan", [le(NaN, 1), nle(NaN, 1), ge(1, NaN), ne(NaN, NaN), le(0, -0), ne(0, -0)], "0 1 0 1 1 0");

function add(a, b) { return a + b; }
function mul(a, b) { return a * b; }
function neg(a) { return -a; }
is("zeros", [mul(0, -1), neg(0), add(-0, -0), add(0, -0)], "-0 -0 -0 0");
is("others", [add("a", 1), add(1, null), add(undefined, 1), mul("7", 2), mul(true, 3), add(1)], "a1 1 NaN 14 3 NaN");
is("wide", [add(140737488355327, 1), add(9007199254740991, 2), mul(1e200, 1e200)], "140737488355328 9007199254740992 Infinity");

function fact(n) { return n < 2 ? 1 : n * fact(n - 1); }
is("fact", [fact(5), fact(20), fact(25), fact(171), fact("6"), fact(null)], "120 2432902008176640000 1.5511210043330986e+25 Infinity 720 1");
function up(n) { return n === 0 ? 0 : 1 + up(n - 1); }
let thrown = "nothing"; try { up(-1); } catch (e) { thrown = e.name; }
is("overflow", [thrown, up(1000)], "RangeError 1000");

function sumTo(n) { let s = 0; for (let i = 1; i <= n; i++) s += i; return s; }
function clamp(x, lo, hi) { if (x < lo) return lo; if (x > hi) return hi; return x; }
function mut(a) { a = a + 1; a *= 2; a--; return a; }
function swap(a, b) { const t = a; a = b; b = t; return a - b; }
function inner(x) { let y = x; { let y = 5; y += 1; } return y; }
function fall(x) { if (x > 0) { return 1; } }
is("bodies", [sumTo(100), sumTo(NaN), clamp(5, 1, 3), clamp(NaN, 0, 1), mut(3), swap(1, 5), inner(2), fall(-1)], "5050 0 3 NaN 7 4 2 undefined");

let z = 0; for (let i = 0; i < 3; i++) { z = z * -1; }
let wide = 140737488355327; for (let i = 0; i < 2; i++) { wide = wide + 1; }
let p = 0.1; for (let i = 0; i <= 2; i++) p += 0.1;
let q = 0; for (let i = 0; i < 5; i++) { for (let j = 0; j < i; j++) { q += i * j; } }
let big = 1; for (let i = 0; i < 1100; i++) { big = big * 2; }
is("loops", [z, wide, p, q, big], "-0 140737488355329 0.4 35 Infinity");

function twice(a) { return a * 2; }
function viaTwice(a) { return twice(a) + 1; }
is("before", [viaTwice(3)], "7");
twice = function (a) { return a * 100; };
is("after", [viaTwice(3)], "301");
console.log(failed ? failed + " wrong" : "js numbers ok");
// The rest of a division, its numbers read from a table so that the compiler does not know them.
for (const [x, y, want] of [[1.5, 4294967296, 1.5], [1, 0.75, 0.25], [5e9, 3, 2], [-1.5, 1, -0.5], [1.5, Infinity, 1.5], [7, 0, NaN], [Infinity, 2, NaN], [-4, 2, -0], [1, 9007199254740991, 1]])
  if (!Object.is(x % y, want)) throw new Error(x + " % " + y + " gave " + x % y);
// A number can use a signed 48-bit word only if the round trip preserves its value and sign.
function quotient(a, b) { return a / b; }
for (const n of [-140737488355329, -140737488355328, 140737488355327, 140737488355328,
                 -0, 0, 0.5, -0.5, 5e-324, 1e300, NaN, Infinity, -Infinity]) {
  if (!Object.is(quotient(n, 1), n)) throw new Error("numeric round trip " + n);
}
