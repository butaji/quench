class P { constructor(x) { this.x = x; } get(i) { return this.x + i; } }
class G extends P { get(i) { return super.get(i) * 2; } }
let bad = 0;
function is(name, got, want) { if (!Object.is(got, want)) { bad++; console.log(name, "got", got, "want", want); } }
function sum(o, n) { let s = 0; for (let i = 0; i < n; i++) s = (s + o.get(i)) & 1023; return s; }
function slow(o, n) { let s = 0; for (let i = 0; i < n; i++) s = (s + Reflect.apply(o.get, o, [i])) & 1023; return s; }
const p = new P(3);
for (let k = 0; k < 400; k++) sum(p, 300);
is("same object", sum(p, 1000), slow(p, 1000));
is("no round", sum(p, 0), 0);
is("float limit", sum(p, 10.5), slow(p, 10.5));
is("no limit given", sum(p, undefined), 0);
p.x = 0.5; is("float field", sum(p, 1000), slow(p, 1000));
p.x = 2 ** 47 - 3; is("field near the edge", sum(p, 1000), slow(p, 1000));
p.x = -0; is("minus zero", sum(p, 7), slow(p, 7));
p.x = "a"; is("text field", sum(p, 5), slow(p, 5));
p.x = 3; is("back to int", sum(p, 1000), slow(p, 1000));
is("another class", sum(new G(4), 1000), slow(new G(4), 1000));
let asked = 0;
const g = new P(1); Object.defineProperty(g, "x", { get() { asked++; return 5; } });
is("getter", sum(g, 50), slow(g, 50)); is("getter asked every round", asked, 100);
function turned(o, n, at, f) { let s = 0; for (let i = 0; i < n; i++) { if (i === at) f(o); s = (s + o.get(i)) & 1023; } return s; }
function want(x1, x2, n, at) { let s = 0; for (let i = 0; i < n; i++) s = (s + (i < at ? x1 : x2) + i) & 1023; return s; }
for (let k = 0; k < 400; k++) turned(new P(3), 300, -1, null);
is("field changed inside", turned(new P(3), 900, 500, o => { o.x = 9; }), want(3, 9, 900, 500));
is("own method inside", turned(new P(3), 900, 500, o => { o.get = i => i + 20; }), want(3, 20, 900, 500));
function written(o, n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + o.get(i)) & 1023; o.x = i & 7; } return s; }
function writes(n) { let s = 0, x = 3; for (let i = 0; i < n; i++) { s = (s + x + i) & 1023; x = i & 7; } return s; }
for (let k = 0; k < 400; k++) written(new P(3), 300);
is("written each round", written(new P(3), 1000), writes(1000));
const old = P.prototype.get;
is("method changed inside", turned(new P(3), 900, 500, () => { P.prototype.get = function (i) { return i + 7; }; }), want(3, 7, 900, 500));
is("method changed before", sum(new P(3), 1000), slow(new P(3), 1000));
P.prototype.get = old; is("method put back", sum(new P(3), 1000), slow(new P(3), 1000));
let threw = ""; try { sum(null, 5); } catch (e) { threw = e.constructor.name; } is("null object", threw, "TypeError"); is("null, no round", sum(null, 0), 0);
console.log(bad ? "js-quiet-rounds " + bad + " wrong" : "js-quiet-rounds ok");
