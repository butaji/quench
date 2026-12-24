// Private and public class fields keep their place by shape: two evaluations of
// one class, subclasses, methods, accessors and wrong receivers must stay apart.
let out = [];
function make(tag) {
  return class P { #a = tag; #n = 0; b = 1; [tag + "x"] = 2; #inc() { return ++this.#n; } get #g() { return this.#a + "!"; } set #g(v) { this.#a = v; }
    step() { this.#n += 2; return this.#inc(); } a() { return this.#a; } set(v) { this.#g = v; return this.#g; } static has(o) { return #a in o; } static read(o) { return o.#a; } };
}
const P1 = make("p"), P2 = make("q");
class S extends P1 { #a = "s"; c = this.b + 5; own() { return this.#a + this.a() + this.c; } }
function run(os, n) { let s = 0; for (let i = 0; i < n; i++) s += os[i % os.length].step(); return s; }
const os = [new P1(), new P2(), new S()];
for (let r = 0; r < 30; r++) run(os, 3000);
out.push(run(os, 3), os.map((o) => o.a()).join(""), os[2].own(), Object.keys(os[2]).join(), Object.keys(new P2()).join());
out.push(os[0].set("z"), os[0].a(), os[1].a(), P1.has(os[2]), P1.has(os[1]), P2.has(os[1]));
for (const [C, o] of [[P1, os[1]], [P2, os[0]], [P1, {}], [P1, 5]]) { try { out.push(C.read(o)); } catch (e) { out.push(e.constructor.name); } }
class Frozen { constructor(o) { return o; } } class F extends Frozen { #x = 1; static r(o) { return o.#x; } }
const plain = { k: 1 }; new F(plain); out.push(F.r(plain)); try { new F(plain); } catch (e) { out.push(e.constructor.name); }
class Z { constructor(o) { return o; } } class Y extends Z { f = 3; } const fz = Object.preventExtensions({}); try { new Y(fz); } catch (e) { out.push(e.constructor.name); }
class A2 extends Array { #q = 7; w = 8; q() { return this.#q + this.w + this.length; } } out.push(new A2(3).q(), new A2(1, 2).q());
class R { f = 1; } Object.defineProperty(R.prototype, "f", { set() { out.push("bad"); }, configurable: true }); out.push(new R().f, new R().f);
class M { #v; constructor(v) { this.#v = v; } #m(x) { return this.#v * x; } get #two() { return this.#v + 2; } set #two(x) { this.#v = x; } #late() { return this.#two; } go() { this.#two = this.#m(3) - 1; return this.#late(); } static kind(o) { return #m in o; } }
let sum = 0; for (let i = 0; i < 20000; i++) sum += new M(i).go(); out.push(sum, M.kind(new M(1)), M.kind({}));
const text = out.join(" ");
console.log(text === "270009 pqp sp6 b,px,c b,qx z! z q true false true TypeError TypeError TypeError TypeError 1 TypeError TypeError 18 17 1 1 599990000 true false" ? "js private fields ok" : text);
