// A class without a constructor is made in place by compiled code like one with an empty constructor.
class P { x = 1; y = 2; sum() { return this.x + this.y; } }
class E {}
class D extends P { z = 3; }
class T { #h = 7; get h() { return this.#h; } static make() { return new this(); } }
const Anon = class { a = "a"; };
const check = (got, want, what) => { if (got !== want) throw new Error(what + ": " + got + " is not " + want); };
const run = (n) => {
  let s = 0;
  for (let i = 0; i < n; i++) {
    const p = new P(), e = new E(), d = new D(), t = T.make(), a = new Anon();
    e.q = i & 1;
    s += p.sum() + e.q + d.sum() + d.z + t.h + a.a.length;
  }
  return s;
};
const want = (n) => n * (3 + 3 + 3 + 7 + 1) + (n >> 1);
for (let r = 0; r < 60; r++) check(run(2000), want(2000), "sum");
check(P.length, 0, "length");
check(E.name, "E", "name");
check(Anon.name, "Anon", "name of a nameless class");
check(new D() instanceof P, true, "instance");
check(Object.keys(new D()).join(), "x,y,z", "keys");
check(E.toString(), "class E {}", "text");
check(P.prototype.constructor, P, "constructor");
let refused = 0;
for (let r = 0; r < 3; r++) try { P(); } catch (x) { if (x instanceof TypeError) refused++; }
check(refused, 3, "a call without new");
class N { t = new.target; } check(new N().t, undefined, "new.target in a field");
class Q { constructor() { throw new Error("made"); } }
class R { q = new Q(); }
let thrown = 0;
for (let r = 0; r < 3000; r++) try { new R(); } catch (x) { if (x.message === "made") thrown++; }
check(thrown, 3000, "a field that throws");
let last;
class S { constructor() { return last; } }
class U extends S { v = 5; }
last = {}; new U(); check(last.v, 5, "a field on what the parent returns");
console.log("js class without constructor ok");
