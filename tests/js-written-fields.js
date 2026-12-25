class P { constructor(x, y) { this.x = x; this.y = y; } add(n) { this.x = this.x + n; this.y = this.y + this.x % 7; return this.y; } }
let bad = 0;
function is(name, got, want) { if (!Object.is(got, want)) { bad++; console.log(name, "got", String(got), "want", String(want)); } }
function many(p, n) { let s = 0; for (let i = 1; i <= n; i++) s = s + p.add(i); return s; }
function plain(x, y, n, from = 1) { let s = 0; for (let i = from; i <= n; i++) { x = x + i; y = y + x % 7; s = s + y; } return [s, x, y]; }
function same(name, x, y, n) { const p = new P(x, y), w = plain(x, y, n); is(name, many(p, n), w[0]); is(name + ", x", p.x, w[1]); is(name + ", y", p.y, w[2]); }
for (let k = 0; k < 400; k++) many(new P(1, 2), 300);
same("ints", 1, 2, 1000); same("no round", 1, 2, 0); same("one round", 1, 2, 1);
same("x grows out of 48 bits", 2 ** 47 - 2000, 2, 1000); same("y grows out of 48 bits", 1, 2 ** 47 - 900, 1000); same("sum grows out of 48 bits", 1, 2 ** 46, 1000);
same("beyond 53 bits", 2 ** 53 - 9, 2, 1000); same("float x", 0.5, 2, 1000); same("float y", 1, 0.25, 1000); same("minus zero rest", -1000, -0, 100);
same("negative rest", -7000, 0, 300); same("NaN", NaN, 2, 100); same("infinite", 1, Infinity, 100);
same("back to ints", 1, 2, 1000);
{ const p = new P("a", 2); many(p, 3); is("text field", p.x, "a123"); }
function turned(p, n, at, f) { let s = 0; for (let i = 1; i <= n; i++) { if (i === at) f(p); s = s + p.add(i); } return s; }
for (let k = 0; k < 400; k++) turned(new P(1, 2), 300, -1, null);
{ let seen; const p = new P(1, 2), w = plain(1, 2, 499); turned(p, 900, 500, o => { seen = [o.x, o.y]; }); is("a call sees x", seen[0], w[1]); is("a call sees y", seen[1], w[2]); is("after the call", p.y, plain(1, 2, 900)[2]); }
{ const p = new P(1, 2), w = plain(9, plain(1, 2, 499)[2], 900, 500); turned(p, 900, 500, o => { o.x = 9; }); is("a call writes x", p.x, w[1]); is("a call writes x, y", p.y, w[2]); }
{ const p = new P(1, 2), w = plain(0.5, plain(1, 2, 499)[2], 900, 500); turned(p, 900, 500, o => { o.x = 0.5; }); is("a call writes a float", p.y, w[2]); }
{ const p = new P(1, 2); let sets = 0, v = 0; turned(p, 900, 500, o => { v = o.x; Object.defineProperty(o, "x", { get() { return v; }, set(n) { sets++; v = n; } }); }); is("a setter from the middle", sets, 401); is("its value", v, plain(1, 2, 900)[1]); }
{ const p = new P(1, 2); let w, err = ""; try { turned(p, 900, 500, o => { w = o.x; Object.freeze(o); }); } catch (e) { err = e.constructor.name; } is("frozen", err, "TypeError"); is("frozen, x", p.x, w); }
{ const p = new P(1, 2); let err = ""; try { turned(p, 900, 500, () => { throw new Error("stop"); }); } catch (e) { err = e.message; } is("thrown", err, "stop"); is("x when thrown", p.x, plain(1, 2, 499)[1]); }
function two(a, b, n) { let s = 0; for (let i = 0; i < n; i++) { a.x = a.x + 1; b.x = b.x + 2; s = s + a.x; } return s; }
for (let k = 0; k < 400; k++) two(new P(1, 2), new P(3, 4), 300);
{ const a = new P(1, 2), b = new P(3, 4); is("two objects", two(a, b, 1000), 501500); is("first", a.x, 1001); is("second", b.x, 2003); }
{ const a = new P(1, 2); let s = 0, x = 1; for (let i = 0; i < 1000; i++) { x = x + 3; s = s + x; } is("one object twice", two(a, a, 1000), s); is("one object twice, x", a.x, 3001); }
function left(p, n, at) { let i = 0; while (true) { p.x = p.x + 1; if (i === at) break; if (i >= n) return -1; p.y = p.y + p.x; i++; } return i; }
for (let k = 0; k < 400; k++) left(new P(1, 2), 300, 299);
{ const p = new P(0, 0); is("left in the middle", left(p, 1000, 700), 700); is("x then", p.x, 701); is("y then", p.y, 700 * 701 / 2); }
{ const p = new P(0, 0); is("left at the end", left(p, 1000, -1), -1); is("x at the end", p.x, 1001); is("y at the end", p.y, 500500); }
function some(p, n) { for (let i = 0; i < n; i++) if ((i & 3) === 0) p.x = p.x + i; else if ((i & 3) === 1) p.y = p.y - p.x; return p.x; }
for (let k = 0; k < 400; k++) some(new P(1, 2), 300);
{ const p = new P(1, 2); let x = 1, y = 2; for (let i = 0; i < 1000; i++) if ((i & 3) === 0) x = x + i; else if ((i & 3) === 1) y = y - x; is("some rounds", some(p, 1000), x); is("some rounds, y", p.y, y); }
function kept(p, n, out) { for (let i = 0; i < n; i++) { p.x = i; if ((i & 255) === 255) out.push({ at: i, x: p.x }); } return out; }
for (let k = 0; k < 200; k++) kept(new P(1, 2), 300, []);
is("objects made meanwhile", kept(new P(1, 2), 2048, []).every(o => o.at === o.x), true);
function texts(p, n) { for (let i = 0; i < n; i++) p.x = "t" + (i & 7); return p.x; }
for (let k = 0; k < 200; k++) texts(new P("a", 2), 300);
{ const p = new P("a", 2); texts(p, 20001); const waste = []; for (let i = 0; i < 20000; i++) waste.push([i]); is("a text kept", p.x, "t0"); }
console.log(bad ? "js-written-fields " + bad + " wrong" : "js-written-fields ok");
