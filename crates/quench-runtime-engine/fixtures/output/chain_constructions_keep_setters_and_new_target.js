// form: vm

const out = [];
const log = (...a) => out.push(a.map((x) => typeof x === "object" && x ? JSON.stringify(x) + ":" + Object.getPrototypeOf(x).constructor.name + ":" + Object.keys(x).join(",") : String(x)).join(" "));
function rep(f, n = 3000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
 class A5 { constructor(v) { this.v = v; } } class B5 extends A5 { constructor(v) { super(v); this.w = v; } } log(rep((i) => new B5(i))); let hits = 0; Object.defineProperty(A5.prototype, "w", { set(x) { hits++; }, get() { return "acc"; }, configurable: true }); log(rep((i) => new B5(i)), hits, new B5(2).w); delete A5.prototype.w; log(rep((i) => new B5(i)), hits); class P6 { constructor(o, b) { this.o = o; this.b = b; } } class D extends P6 { constructor(o, s, f) { super(o, s); this.f = f; } } class S6 extends D {} class T6 extends D { constructor() { super(1, 2, 3); this.t = new.target === T6; } } function Other() {} Other.prototype = { tag: 1 }; const viaReflect = rep((i) => Reflect.construct(D, [i, 2, 3], Other)); log(rep((i) => new S6(i, 2, 3)), rep((i) => new T6()), viaReflect.tag, viaReflect instanceof D, Object.keys(viaReflect).join()); print(out.join(" | ")); 
// expect: {"v":2999,"w":2999}:B5:v,w | {"v":2999}:B5:v 3000 acc | {"v":2999,"w":2999}:B5:v,w 3001 | {"o":2999,"b":2,"f":3}:S6:o,b,f {"o":1,"b":2,"f":3,"t":true}:T6:o,b,f,t 1 false o,b,f
