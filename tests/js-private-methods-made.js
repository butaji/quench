// Compiled code makes an object with private methods in place: the methods are values of its first layout.
const check = (got, want, what) => { if (got !== want) throw new Error(what + ": " + got + " is not " + want); };
const refuses = (f, what) => { try { f(); } catch (e) { if (e instanceof TypeError) return; throw e; } throw new Error(what + " was allowed"); };
class V {
  #x = 1; #y = "y"; z = null;
  constructor(a) { this.#x = a; }
  #twice() { return this.#x * 2; }
  #name() { return this.#y; }
  run() { return this.#twice() + this.#name().length + (this.z === null ? 1 : 0); }
  spoil() { this.#twice = 1; }
  static has(o) { return #twice in o; }
  static of(o) { return o.#twice(); }
}
class M { #only() { return 7; } go() { return this.#only(); } }
class G { #v = 3; #m() { return this.#v; } get #g() { return this.#m() + 1; } set #g(n) { this.#v = n; } go(n) { this.#g = n; return this.#g; } }
class D extends V { #x = 50; #twice() { return this.#x; } both() { return this.run() + this.#twice(); } }
const make = (k) => class { #m() { return k; } go() { return this.#m(); } static ask(o) { return o.#m(); } };
const A = make(1), B = make(2);
const round = (n) => {
  let s = 0;
  for (let i = 0; i < n; i++) s += new V(i).run() + new M().go() + new G().go(i) + new D(i).both() + new A().go() + new B().go();
  return s;
};
const want = (n) => { let s = 0; for (let i = 0; i < n; i++) s += (2 * i + 2) + 7 + (i + 1) + (2 * i + 2 + 50) + 1 + 2; return s; };
for (let r = 0; r < 60; r++) check(round(2000), want(2000), "sum");
check(Object.keys(new V(1)).join(), "z", "keys");
check(V.has(new V(1)), true, "a brand"); check(V.has({}), false, "no brand"); check(V.of(new D(4)), 8, "the parent's method");
for (let r = 0; r < 3; r++) { refuses(() => new V(1).spoil(), "a write to a private method"); refuses(() => A.ask(new B()), "a method of another class"); }
check(A.ask(new A()), 1, "own method");
console.log("js private methods made ok");
