// A name read many times keeps its place in the global object. Deleting it, defining it again, turning it into a getter or hiding it by a later script is seen at once.
const out = [], G = globalThis, run = (0, eval);
G.a1 = 1; const ra = () => a1; for (let i = 0; i < 30000; i++) ra();
out.push(ra()); a1 = 2; out.push(ra()); G.a1 = 3; out.push(ra());
delete G.a1; try { ra(); } catch (e) { out.push(e.name, e.message); } out.push(typeof a1);
G.a1 = 4; out.push(ra());
let n = 0; Object.defineProperty(G, "a1", { get() { n++; return this === G ? "got" + n : "?"; }, configurable: true }); out.push(ra(), ra(), n);
Object.defineProperty(G, "a1", { value: 7, writable: true, configurable: true }); out.push(ra(), ra(), n);
const m = x => Math.abs(x); for (let i = 0; i < 30000; i++) m(i);
const M = Math; Math = { abs: x => "mine" + x }; out.push(m(-1)); Math = M; out.push(m(-1));
const type = () => typeof zz; for (let i = 0; i < 30000; i++) type(); out.push(type()); G.zz = 1; out.push(type()); delete G.zz; out.push(type());
Object.setPrototypeOf(Object.prototype, null); Object.prototype.up = "up"; const ru = () => up; out.push(ru()); G.up = "own"; out.push(ru()); delete G.up; out.push(ru()); delete Object.prototype.up;
try { ru(); } catch (e) { out.push(e.name); }
const keys = Object.keys(G).filter(k => /^k\d$/.test(k)); G.k1 = 1; G.k2 = 2; G.k3 = 3; out.push(keys.length, Object.keys(G).filter(k => /^k\d$/.test(k)).join());
run("var ev = 5; function ef() { return ev; }"); const re = () => ev + ef(); for (let i = 0; i < 30000; i++) re(); out.push(re()); run("ev = 6"); out.push(re()); out.push(delete G.ev, typeof ev);
const cp = () => Infinity + (undefined === void 0) + (NaN !== NaN); for (let i = 0; i < 30000; i++) cp(); out.push(cp());
console.log(out.join("\n"));
