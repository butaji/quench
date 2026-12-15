// prelude: derived_construct
// The derived return rules: an object overrides, `undefined` yields `this`, a primitive is a
// TypeError, `undefined` before `super` a ReferenceError, an object without `super` is kept;
// a parent's returned object becomes the child's `this`.
class A { constructor(x) { this.a = x; } }
class R extends A { constructor(k) { super(k); if (k % 2) return { odd: k }; } }
class RP extends A { constructor() { super(1); return 5; } }
class RU extends A { constructor() { return undefined; } }
class RO extends A { constructor() { return { o: 1 }; } }
print([JSON.stringify(rep((i) => new R(i))), new R(2) instanceof R, new R(2).a,
  rep(() => thrown(() => new RP())), rep(() => thrown(() => new RU())), JSON.stringify(rep(() => new RO()))].join(" "));
class PO { constructor() { return { po: 1 }; } }
class DPO extends PO { constructor() { super(); this.d = 2; } }
const d = rep(() => new DPO());
print([JSON.stringify(d), d instanceof DPO].join(" "));
// expect: {"odd":1999} true 2 TypeError ReferenceError {"o":1}
// expect: {"po":1,"d":2} false
