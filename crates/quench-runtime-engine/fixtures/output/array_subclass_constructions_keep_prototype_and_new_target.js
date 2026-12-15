// forms: Specialized
// prelude: super_chain
 class M extends Array { constructor(n) { super(n); } } M.prototype.klass = "m"; log(rep((i) => new M(3)).length, rep((i) => new M(2)).klass, new M(1, 2, 3).length, new M("a")[0], Array.isArray(new M(2)) && new M(2) instanceof M); try { rep((i) => new M(-1)); } catch (e) { log(e.name); } function F() {} F.prototype = Object.create(Array.prototype); F.prototype.tag = "F"; log(Reflect.construct(M, [3], F).tag, Reflect.construct(M, [3], F) instanceof M); print(out.join(" | ")); 
// expect: 3 m 1 a true | RangeError | F false
