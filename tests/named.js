// What a function is called: by its own word, or by what it is given to.
(function () {
  function f() {} const g = () => 1, h = function () {}, k = function own() {};
  class C { m() {} static s() {} get x() { return 1; } "text"() {} #p() {} told() { return this.#p.name; } f = () => 1; }
  const D = class {}, E = class Q {};
  const o = { a() {}, b: () => 1, c: function () {}, async d() {}, *e() {}, "f": x => x, g: async () => 1, h: class {} };
  console.log(f.name, g.name, h.name, k.name, C.name, D.name, E.name);
  console.log(new C().m.name, C.s.name, new C().text.name, new C().told(), new C().f.name);
  console.log(Object.keys(o).map(k => o[k].name).join());
  let z; z = () => 1;
  let y; y ??= function () {};
  console.log(z.name, y.name, (() => 1).name === "", (function () {}).name === "");
  function q({ a = () => 1 } = {}, b = class {}) { return a.name + b.name; }
  console.log(q());
  const m = {}; m.z = function () {};
  console.log(m.z.name === "", true ? (x => x).name : 1);
})();
class A { constructor() { this.n = this.constructor.name; } } class B extends A {}
class N { static name = "z"; }
console.log(new B().n, N.name);
console.log("".constructor.name, (1).constructor.name, [].constructor.name, ({}).constructor.name, (() => 1).constructor.name, Map.name, Promise.name, TypeError.name, Object.keys.name);
