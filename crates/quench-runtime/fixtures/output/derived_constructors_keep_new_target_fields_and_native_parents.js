// prelude: derived_construct
// `new.target` through the chain and through `Reflect.construct`, class fields on both sides
// of `super`, `extends null`, native parents (`Array`, `Error`) and a proxy parent.
class NT { constructor() { this.t = new.target.name; } }
class NT1 extends NT { constructor() { super(); this.u = new.target === NT2; } }
class NT2 extends NT1 { constructor() { super(); } }
const n2 = rep(() => new NT2());
const rc = Reflect.construct(NT1, [], NT2);
print([n2.t, n2.u, Object.getPrototypeOf(n2) === NT2.prototype, rc.t, rc.u, Object.getPrototypeOf(rc) === NT2.prototype].join(" "));
class F0 { f0 = 1; constructor(x) { this.x = x; } }
class F1 extends F0 { f1 = this.x + 1; constructor(x) { super(x * 2); this.y = this.f1 * 10; } }
print(JSON.stringify(rep((i) => new F1(i))));
class Nl extends null { constructor() { super(); } }
class Nl2 extends null { constructor() { return Object.create(Nl2.prototype); } }
print([rep(() => thrown(() => new Nl())), rep(() => new Nl2()) instanceof Nl2].join(" "));
class Arr extends Array { constructor(n) { super(); this.tag = n; for (let i = 0; i < n; i++) this.push(i); } }
const arr = rep((i) => new Arr(i % 5));
class Err extends Error { constructor(m) { super("E:" + m); this.name = "Err"; this.code = m; } }
const er = rep((i) => new Err(i));
print([arr.length, arr.tag, Array.isArray(arr), arr instanceof Arr, JSON.stringify(arr),
  er.message, er.code, er instanceof Error, String(er), typeof er.stack].join(" "));
class A { constructor(x) { this.a = x; } }
const PP = new Proxy(A, {});
class DP extends PP { constructor(x) { super(x); this.p = 1; } }
const dp = rep(() => new DP(3));
print([JSON.stringify(dp), dp instanceof A].join(" "));
// expect: NT2 true true NT2 true true
// expect: {"f0":1,"x":3998,"f1":3999,"y":39990}
// expect: TypeError true
// expect: 4 4 true true [0,1,2,3] E:1999 1999 true Err: E:1999 string
// expect: {"a":3,"p":1} true
