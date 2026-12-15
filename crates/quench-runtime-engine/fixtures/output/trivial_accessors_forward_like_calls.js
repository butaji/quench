// forms: Specialized

const o = [];
class P { constructor(x) { this._x = x; } get x() { return this._x; } set x(v) { this._x = v; } get k() { return 7; } get self() { return this; } }
class Q extends P { constructor(x) { super(x); this.extra = 1; } }
class R extends P { constructor(x) { super(x); this.other = 2; this.more = 3; } }
class V { #x; constructor(x) { this.#x = x; } get x() { return this.#x; } set x(v) { this.#x = v; } }
const objs = [new P(1), new Q(2), new R(3)];
function poly(n) { let s = 0; for (let i = 0; i < n; i++) { const p = objs[i % 3]; s += p.x + p.k + (p.self === p ? 1 : 0); } return s; }
o.push(poly(3000));
function sets(n) { for (let i = 0; i < n; i++) objs[i % 3].x = i; return objs.map(p => p.x).join(); }
o.push(sets(3000));
const vs = [new V(1), new V(2)];
function priv(n) { let s = 0; for (let i = 0; i < n; i++) s += vs[i & 1].x; return s; }
o.push(priv(2000));
function privSet(n) { for (let i = 0; i < n; i++) vs[i & 1].x = i; return vs[0].x + ":" + vs[1].x; }
o.push(privSet(2000));
Object.defineProperty(objs[1], "_x", { get() { throw new Error("inner"); } });
function thr(n) { try { let s = 0; for (let i = 0; i < n; i++) s += objs[i % 3].x; return s; } catch (e) { return e.message; } }
o.push(thr(30));
function redefine(n) { let s = 0; for (let i = 0; i < n; i++) { if (i === n / 2) Object.defineProperty(P.prototype, "x", { get() { return -1; }, configurable: true }); s += objs[0].x; } return s; }
o.push(redefine(1000));
class N { get name() { return "nm"; } } const nn = new N();
function nm(n) { let s = ""; for (let i = 0; i < n; i++) s = nn.name; return s + nn.name.length; }
o.push(nm(3000));
Object.defineProperty(Number.prototype, "me", { get() { return this; }, configurable: true });
function pm(n) { let t; for (let i = 0; i < n; i++) t = typeof (5).me; return t; }
o.push(pm(3000));
print(o.join("|"));
// expect: 30000|2997,2998,2999|3000|1998:1999|inner|1498000|nm2|object
