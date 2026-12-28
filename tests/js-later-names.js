// A function of 128 characters or more waits until it is called and carries the names that its text uses.
// Every outer name it uses, also one deep inside a list, has to be among them.
const pad = " ".repeat(200);
const bodies = [
  "{ g(); }", "{ 1; g(); }", "if (a) { g(); }", "for (const k of [1]) { g(k); }", "for (k = 0; k < 1; k++) { g(); }",
  "[g()];", "{ g(), 1; }", "{ var y = g(); }", "{ +g(); }", "{ g().a; }", "{ (g, g()); }", "{ ({ x: g() }); }",
  "try { g(); } catch (e) { throw e; }", "switch (1) { case 1: g(); }", "{ { { g(); } } }", "{ [[g()]]; }",
  "a.b(1, [g()]);", "{ `${g()}`; }", "{ (() => { g(); })(); }", "while (k < 1) { g(); k++; }",
];
for (const body of bodies) {
  let calls = 0;
  const outer = eval("(function outer(g, a) { return function () { let k = 0;" + pad + body + " }; })");
  outer(() => { calls++; return () => 1; }, { b() {} })();
  if (calls < 1) throw new Error("not called: " + body);
}
function f(g) {
  return (o) => {
    ks = [1];
    if (o) { const ks = [1]; for (const k of ks) { const t = g(k); } return 1; }
    for (const k of ks) { const t = g(k); }
    return 1;
  };
}
var ks;
if (f((x) => x)() !== 1) throw new Error("the outer name is lost");
