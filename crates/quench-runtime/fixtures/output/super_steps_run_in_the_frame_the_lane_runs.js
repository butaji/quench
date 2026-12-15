// prelude: derived_construct
// The steps of `super(...)` the lane makes in the frame it runs (`dispatch_fast::derived_frames`):
// an implicit constructor, whose rest list applies as a dense array, and spread arguments; an
// instance initializer that throws once `this` is bound, caught in the constructor; a second
// `super` caught after the parent ran again; `this` read before `super`, caught, then `super`.
class B0 { constructor(a, b) { this.s = a + b; } }
class B1 extends B0 {}
class B2 extends B1 { constructor(a) { super(a, 1); this.t = this.s * 2; } }
class B3 extends B0 { constructor(...xs) { super(...xs); this.n = xs.length; } }
print([JSON.stringify(rep((i) => new B2(i))), rep((i) => new B2(i)) instanceof B1, JSON.stringify(rep((i) => new B3(i, 2, 3)))].join(" "));
let boom = false;
class I0 { constructor() { this.i0 = 1; } }
class I1 extends I0 { f = (() => { if (boom) throw new Error("f"); return 2; })(); constructor() { try { super(); } catch (e) { this.caught = e.message; } } }
const i1 = JSON.stringify(rep(() => new I1()));
boom = true;
print([i1, JSON.stringify(rep(() => new I1()))].join(" "));
class A { constructor(x) { this.a = x; } }
class D3 extends A { constructor() { super(1); try { super(2); } catch (e) { this.second = e.constructor.name; } } }
class TB extends A { constructor() { let r = "none"; try { const t = this; r = typeof t; } catch (e) { r = e.constructor.name; } super(r); } }
print([JSON.stringify(rep(() => new D3())), JSON.stringify(rep(() => new TB()))].join(" "));
// expect: {"s":2000,"t":4000} true {"s":2001,"n":3}
// expect: {"i0":1,"f":2} {"i0":1,"caught":"f"}
// expect: {"a":1,"second":"ReferenceError"} {"a":"ReferenceError"}
