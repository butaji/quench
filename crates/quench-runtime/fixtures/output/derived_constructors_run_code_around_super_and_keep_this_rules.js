// prelude: derived_construct
// Code before and after `super(...)`, a three-class chain, `this` bound only by `super`,
// a missing `super`, `this` before `super`, a second `super`, and `super` from an arrow.
class A { constructor(x) { this.a = x; } }
class B extends A { constructor(x, o) { const d = o ? o.d : 1; super(x + d); this.b = this.a * 2; } }
class C extends B { constructor(x) { if (x < 0) x = 0; super(x, { d: 10 }); this.c = this.b + 1; } }
const c = rep((i) => new C(i));
print([JSON.stringify(c), Object.keys(c).join(","), c instanceof C && c instanceof B && c instanceof A, c.constructor.name].join(" "));
class M extends A { constructor(x) { if (x) super(x); } }
print([rep(() => thrown(() => new M(0))), rep(() => new M(1).a)].join(" "));
class T extends A { constructor() { this.z = 1; super(1); } }
class D2 extends A { constructor() { super(1); super(2); } }
print([rep(() => thrown(() => new T())), rep(() => thrown(() => new D2()))].join(" "));
class AR extends A { constructor(x) { const f = () => super(x + 1); f(); this.y = this.a; } }
print(String(rep((i) => new AR(i)).y));
class L0 { constructor(v) { this.v = [v]; } }
class L1 extends L0 { constructor(v) { super(v + 1); this.v.push(1); } }
class L2 extends L1 { constructor(v) { super(v + 1); this.v.push(2); } }
class L3 extends L2 { constructor(v) { super(v + 1); this.v.push(3); } }
class L4 extends L3 { constructor(v) { super(v + 1); this.v.push(4); } }
print(rep((i) => new L4(i)).v.join("-"));
// expect: {"a":2009,"b":4018,"c":4019} a,b,c true C
// expect: ReferenceError 1
// expect: ReferenceError ReferenceError
// expect: 2000
// expect: 2003-1-2-3-4
