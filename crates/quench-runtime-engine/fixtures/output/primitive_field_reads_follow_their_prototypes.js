// form: vm

const out = [];
const log = (...a) => out.push(a.map((x) => typeof x === "object" && x ? JSON.stringify(x) + ":" + Object.getPrototypeOf(x).constructor.name + ":" + Object.keys(x).join(",") : String(x)).join(" "));
function rep(f, n = 3000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
 const vals = [1.5, 0, true, false, 10n, Symbol("q"), "str", 5]; function f(p) { return p.isColor ? 1 : 0; } log(rep(() => vals.map(f).join())); Number.prototype.isColor = "num"; log(vals.map(f).join()); delete Number.prototype.isColor; Object.defineProperty(Number.prototype, "isColor", { get() { "use strict"; return typeof this; }, configurable: true }); log(vals.map(f).join()); delete Number.prototype.isColor; let calls = 0; for (let i = 0; i < 4000; i++) { if (i === 2000) Boolean.prototype.isColor = 1; calls += f(true); } log(calls); delete Boolean.prototype.isColor; const toString = Number.prototype.toString; delete Number.prototype.toString; function t(p) { return typeof p.toString; } log(rep(() => t(1.5), 50)); Number.prototype.toString = toString; try { rep(() => f(null), 5); } catch (e) { log(e.constructor.name); } print(out.join(" | ")); 
// expect: 0,0,0,0,0,0,0,0 | 1,1,0,0,0,0,0,1 | 1,1,0,0,0,0,0,1 | 2000 | function | TypeError
