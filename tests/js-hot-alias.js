// Two names hold one object. What compiled code knows of it through one name must end when it changes through the other.
function moved(x, y, k) { let s = x.a + x.b; y.a = k; s += x.a; y.b = x.a + 1; return s + x.b; }
function grown(x, y, k) { let s = x.a; y["n" + (k % 3)] = k; s += x.a; y.late = s; return s + x.a + x.late; }
function gone(x, y, k) { let s = x.a; if (k % 5 === 0) delete y.b; s += x.a; return s + (x.b === undefined ? 1000 : x.b); }
function turned(x, y, k) { let s = x.a; if (k % 7 === 0) Object.defineProperty(y, "a", { get() { return -1; }, configurable: true }); return s + x.a; }
function inner(x, y, k) { let s = x.p.a; y.p = { a: k }; s += x.p.a; y.p.a = 2 * k; return s + x.p.a; }
function kinds(x, y, k) { let s = x.a * 2; y.a = k & 1 ? k + 0.5 : k; s += x.a * 2; y.a = "t"; return s + x.a; }
const same = (f, o, other) => { let t = 0; for (let k = 1; k < 40000; k++) { const x = o(k), y = other && k % 2 ? o(k + 1) : x; const r = f(x, y, k); t = typeof r === "string" ? (t * 31 + r.length + parseFloat(r)) % 1000003 : (t * 31 + r) % 1000003; } return t; };
const said = [];
for (const [f, o] of [[moved, k => ({ a: k, b: 2 })], [grown, k => ({ a: k, b: 2 })], [gone, k => ({ a: k, b: 2 })], [turned, k => ({ a: k, b: 2 })], [inner, k => ({ p: { a: k }, q: 1 })], [kinds, k => ({ a: k, b: 2 })]])
  said.push(f.name, same(f, o, false), f === grown ? "" : same(f, o, true));
const one = { a: 1, b: 2 };
let total = 0;
for (let k = 0; k < 60000; k++) { const y = one; total += one.a; y.a = (k * 7) & 255; total += one.a; if (k === 50000) y.c = 1; y.b = one.a + 1; total += one.b; }
said.push(total, JSON.stringify(one));
const expected = 'moved 825045 117779 grown 695530  gone 456789 730881 turned 615198 76306 inner 556424 342498 kinds 354417 131526 23006680 {"a":153,"b":154,"c":1}';
if (said.join(" ") !== expected) throw new Error(said.join(" "));
console.log("ok");
