// The answer of a function of the user is asked for its truth; a truth of our own is not asked as if it were a value of JS.
const said = [], say = (...xs) => said.push(xs.join(" "));
const ways = ["find", "findIndex", "findLast", "findLastIndex"];
const answers = ["", 0, -0, NaN, null, undefined, false, 0n, "0", 1, {}, true];
for (const make of [n => new Float64Array(n), n => new BigInt64Array(n)])
  for (const way of ways) {
    const line = [];
    for (const a of answers) { let n = 0; const r = make(3)[way](() => { n++; return a; }); line.push(n + ":" + String(r)); }
    say(way, line.join(" "));
  }
const fault = f => { try { return String(f()); } catch (e) { return e.name; } };
say(fault(() => new Intl.NumberFormat("en", { minimumFractionDigits: -1 })));
say(fault(() => new Intl.NumberFormat("en", { maximumFractionDigits: 101 })));
say(fault(() => new Intl.DateTimeFormat("en", { fractionalSecondDigits: 0 })));
say(fault(() => new Intl.NumberFormat("en", { minimumFractionDigits: 2 }).format(1)));
for (const v of [true, false, 1, "", undefined]) say(new Intl.Locale("en", { numeric: v }).toString());
// The old way to call a constructor leaves one symbol on the object, a symbol like any other.
const o = Object.create(Intl.NumberFormat.prototype);
Intl.NumberFormat.call(o);
const keys = Reflect.ownKeys(o);
say(keys.length, typeof keys[0], String(keys[0]));
const right = `
find 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 1:0 1:0 1:0 1:0
findIndex 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 1:0 1:0 1:0 1:0
findLast 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 1:0 1:0 1:0 1:0
findLastIndex 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 1:2 1:2 1:2 1:2
find 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 1:0 1:0 1:0 1:0
findIndex 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 1:0 1:0 1:0 1:0
findLast 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 3:undefined 1:0 1:0 1:0 1:0
findLastIndex 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 3:-1 1:2 1:2 1:2 1:2
RangeError
RangeError
RangeError
1.00
en-u-kn
en-u-kn-false
en-u-kn
en-u-kn-false
en
1 symbol Symbol(IntlLegacyConstructedSymbol)
`.trim();
if (said.join("\n") !== right) throw Error("said\n" + said.join("\n") + "\nnot\n" + right);
console.log("truth kinds ok");
