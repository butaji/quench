// Fields with a fixed start value are written together once a class has made an object of the same layout.
function same(got, want) { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
function kind(f) { try { return f(); } catch (e) { return e.constructor.name; } }
class P { a = 1; "b c" = "t"; d; #e = null; f = true; g = -0; h = this.a + 1; i = 0.5; get e() { return this.#e; } set e(v) { this.#e = v; } }
class Q extends P { a = 5; j = 2; #e = 9; own() { return this.#e; } }
class Plain { x = 0; y = 0; constructor(x) { if (x) this.x = x; } }
class Indexed { 1 = "one"; z = 2; 0 = "zero"; }
class Given { constructor(o) { return o; } }
class Onto extends Given { p = 1; #q = 2; r = 3; static q(o) { return o.#q; } }
class Many { a0 = 0; a1 = 1; a2 = 2; a3 = 3; a4 = 4; a5 = 5; a6 = 6; a7 = 7; a8 = 8; a9 = 9; a10 = 10; a11 = 11; a12 = 12; }
for (let i = 0; i < 4; i++) {
  const p = new P(), q = new Q();
  same(Object.keys(p), "a,b c,d,f,g,h,i"); same([p.a, p["b c"], p.d, p.e, p.f, Object.is(p.g, -0), p.h, p.i], "1,t,,,true,true,2,0.5"); same("d" in p, true);
  p.e = 4; same(p.e, 4); same(new P().e, null);
  same(Object.keys(q), "a,b c,d,f,g,h,i,j"); same([q.a, q.h, q.j, q.e, q.own()], "5,2,2,,9");
  const s = new Plain(i), t = new Plain(); s.y = 7; same([s.x, s.y, t.x, t.y], [i, 7, 0, 0]); s.w = 1; same(Object.keys(new Plain()), "x,y");
  same(Object.keys(new Indexed()), "0,1,z"); same(new Indexed()[1], "one");
  same(Object.values(new Many()), "0,1,2,3,4,5,6,7,8,9,10,11,12");
  const o = new Onto({}); same([o.p, o.r, Onto.q(o)], "1,3,2"); same(kind(() => new Onto(o)), "TypeError"); same(kind(() => new Onto(Object.freeze({}))), "TypeError");
  const held = new Onto({ r: 8, s: 1 }); same(Object.entries(held), "r,3,s,1,p,1"); same(new Onto([4]).p, 1);
  same(new Onto({ get p() { return 6; } }).p, 1); same(new Onto({ set p(v) { throw 1; } }).p, 1);
}
Object.defineProperty(Object.prototype, "x", { set() { throw new Error("called"); }, configurable: true }); same(new Plain().x, 0); delete Object.prototype.x;
console.log("js class start ok");
