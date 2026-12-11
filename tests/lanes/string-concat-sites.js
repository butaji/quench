// `+` sites that settle on strings: a string with Numbers, strings, objects whose valueOf or
// toString runs, BigInts, a Symbol's TypeError, and a site whose operands change kind.
function build(n) { let s = ""; for (let i = 0; i < n; i++) s += i; return s; }
function mixed(x) { return "v" + x; }
let log = [];
const counted = { valueOf() { log.push("valueOf"); return 7; }, toString() { return "T"; } };
const stringy = { toString() { log.push("toString"); return "S"; } };
let total = 0;
for (let k = 0; k < 3000; k++) total += build(20).length + mixed(k).length;
const kinds = [1.5, -0, NaN, 2n ** 70n, true, null, undefined, counted, stringy, "x", [1, 2]];
const out = kinds.map(mixed);
let thrown;
try { mixed(Symbol("s")); } catch (e) { thrown = e.constructor.name; }
let flip = 0; const sum = (a, b) => a + b;
for (let k = 0; k < 2000; k++) flip = sum(k % 2 ? "a" : 1, k);
console.log(total, out.join("|"), log.join(","), thrown, flip, sum(1, 2), sum("1", 2));
