// form: vm

const out = [];
const log = (...a) => out.push(a.map((x) => typeof x === "object" && x ? JSON.stringify(x) + ":" + Object.getPrototypeOf(x).constructor.name + ":" + Object.keys(x).join(",") : String(x)).join(" "));
function rep(f, n = 3000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
 class P1 { constructor(a, b) { this.a = a; this.b = b; } } class RF extends P1 { constructor(...args) { super(...args); this.y = 1; } } class RF2 extends RF { constructor(...args) { super(...args); this.z = "k"; this.u = null; } } class RF3 extends P1 { constructor(...args) { super(...args); this.y = args.length; } } log(rep((i) => new RF(i, 2)), rep((i) => new RF2(i)), rep((i) => new RF3(i, 2, 3)), rep(() => new RF2())); function NT() {} NT.prototype = { mark: "nt" }; log(Reflect.construct(RF2, [1, 2], NT).mark, Reflect.construct(RF2, [1, 2], NT) instanceof RF2); class Z9 { constructor(v) { this.z9 = v; } } Object.setPrototypeOf(RF, Z9); log(rep((i) => new RF2(i))); print(out.join(" | ")); 
// expect: {"a":2999,"b":2,"y":1}:RF:a,b,y {"a":2999,"y":1,"z":"k","u":null}:RF2:a,b,y,z,u {"a":2999,"b":2,"y":3}:RF3:a,b,y {"y":1,"z":"k","u":null}:RF2:a,b,y,z,u | nt false | {"z9":2999,"y":1,"z":"k","u":null}:RF2:z9,y,z,u
