// By-name stores and loads in sloppy functions against Node: a block-scoped local never captures the
// function's by-name store to the same name outside its block (fuzzer seed 1622), and with, eval, arguments
// and self-name bindings keep their own resolution.
const out = [];
function t(name, f) { try { out.push(name + ":" + JSON.stringify(f())); } catch (e) { out.push(name + ":E" + e.constructor.name); } }
t("block-shadow", function () { r1 = 1; { let r1 = 2; } return [typeof globalThis.r1, r1]; });
t("with-block-let", function () { { let y = 1; with ({}) { y = 2; } return y; } });
t("with-fn-let", function () { let x = 1; with ({}) { x = 2; } return x; });
t("with-var", function () { var v = 1; with ({}) { v = 2; } return v; });
t("with-param", function (p = 0) { with ({}) { p = 3; } return p; });
t("with-obj", function () { var o = { z: 1 }; var z = 0; with (o) { z = 5; } return [o.z, z]; });
t("arguments", function (a) { with ({}) { arguments = 7; } return arguments; });
t("selfname", function () { var g = function h() { with ({}) { h = 1; } return typeof h; }; return g(); });
t("selfname-strict", function () { "use strict"; var g = function h() { eval("h = 1"); return typeof h; }; return g(); });
t("eval-let", function () { let e1 = 1; eval("e1 = 2"); return e1; });
t("eval-block-let", function () { { let e2 = 1; eval("e2 = 2"); return e2; } });
t("eval-var-new", function () { eval("var e3 = 4"); e3 = 5; return e3; });
t("catch-param", function () { try { throw 1; } catch (c) { with ({}) { c = 9; } return c; } });
t("const-with", function () { const k = 1; with ({}) { k = 2; } return k; });
t("block-const-with", function () { { const k2 = 1; with ({}) { k2 = 2; } return k2; } });
t("class-inner", function () { class C { m() { eval("C = 1"); } } new C().m(); return 0; });
t("tdz-with", function () { with ({}) { q = 1; } let q; return q; });
t("loop-let-with", function () { let s = []; for (let i = 0; i < 2; i++) { with ({}) { i = i; } s.push(i); } return s; });
t("block-shadow-read", function () { r2 = 3; const a = r2; { let r2 = 4; } return a; });
t("nested-closure", function () { { let w = 1; var f = () => { with ({}) { w = 6; } }; f(); return w; } });
console.log(out.join("\n"));
