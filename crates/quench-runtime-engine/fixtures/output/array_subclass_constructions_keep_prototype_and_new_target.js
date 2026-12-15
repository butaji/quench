// form: vm

const out = [];
const log = (...a) => out.push(a.map((x) => typeof x === "object" && x ? JSON.stringify(x) + ":" + Object.getPrototypeOf(x).constructor.name + ":" + Object.keys(x).join(",") : String(x)).join(" "));
function rep(f, n = 3000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
 class M extends Array { constructor(n) { super(n); } } M.prototype.klass = "m"; log(rep((i) => new M(3)).length, rep((i) => new M(2)).klass, new M(1, 2, 3).length, new M("a")[0], Array.isArray(new M(2)) && new M(2) instanceof M); try { rep((i) => new M(-1)); } catch (e) { log(e.name); } function F() {} F.prototype = Object.create(Array.prototype); F.prototype.tag = "F"; log(Reflect.construct(M, [3], F).tag, Reflect.construct(M, [3], F) instanceof M); print(out.join(" | ")); 
// expect: 3 m 1 a true | RangeError | F false
