class P { constructor(x, y) { this.x = x; this.y = y; } sum() { return this.x + this.y; } }
class Q extends P { #z = 1; constructor(x) { super(x, x + 1); this.w = this.#z + x; } get z() { return this.#z; } }
class R { constructor(n = 2, ...rest) { this.n = n + rest.length + arguments.length; if (n === 7) return { n: 7 }; } }
class S extends P { constructor(ok) { if (ok) super(1, 2); } }
let t = 0;
for (let i = 0; i < 60000; i++) { const q = new Q(i % 10); t += q.sum() + q.w + q.z + new R(i % 8, 1).n + new R().n + new S(true).x; }
if (t !== 1537500) throw new Error("wrong sum " + t);
const fails = f => { try { f(); } catch (e) { return e.name; } return "no error"; };
const got = [fails(() => new S(false)), fails(() => P(1, 2)), fails(() => Q.call({}, 1)), new Q(3) instanceof P, Q.name, P.length, String(Reflect.construct(P, [1, 2], Q) instanceof Q)].join();
if (got !== "ReferenceError,TypeError,TypeError,true,Q,2,true") throw new Error(got);
console.log("js hot class ok");
