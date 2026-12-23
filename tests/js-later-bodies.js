// A function's body is parsed again at its first call: what the code around it can see must not change.
const same = (got, want) => { if (got !== want) throw new Error("got " + String(got) + ", want " + String(want)); };
function called(flag) { if (flag !== true) return reader(); return "called, and this text makes the body long enough"; }
function reader() { same(typeof reader.caller, "function"); return arguments.callee.caller(true); }
same(called(), "called, and this text makes the body long enough");
function outer(a) { /* the source text of a skipped body stays exact: é */ return [function (x) { return a + x + this.k; /* long enough to be skipped by the parser */ }, () => arguments[0] /* the arrow sees the arguments of outer, long enough */]; }
same(outer.toString().slice(0, 40), "function outer(a) { /* the source text o");
const made = outer(4);
same(made[0].call({ k: 1 }, 2), 7);
same(made[1](9), 4);
same(made[1].toString(), "() => arguments[0] /* the arrow sees the arguments of outer, long enough */".slice(0, 18));
class Point { constructor(x, y) { this.x = x; this.y = y; this.sum = () => { return this.x + this.y; /* and long enough to be skipped too */ }; } #p = 3; p() { return this.#p + this.x; /* a private name keeps the body whole */ } }
same(new Point(1, 2).sum(), 3); same(new Point(1, 2).p(), 4);
function strict() { "use strict"; return this === undefined && (function () { return this === undefined; /* strictness is inherited by the skipped body */ })(); }
same(strict(), true);
for (const bad of ["function f() { let a; let a; /* an early error inside a body that would be skipped */ }", "function f() { return 1 + ; /* a syntax error inside a body that would be skipped, too */ }", "(() => { break; /* a jump out of nothing, in a body that would be skipped, too ......... */ })"]) {
  let name = "none";
  try { (0, eval)(bad); } catch (e) { name = e.name; }
  same(name, "SyntaxError");
}
let line = 0;
function thrower() {
  const text = "padding, so that this body is long enough to be parsed again later";
  return new Error(text);
}
same(thrower().message.length, 66);
console.log("js later bodies ok");
