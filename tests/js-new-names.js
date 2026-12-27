function f(){ var a; { let b = 1; var c; } return [a, c].every(x => x === undefined); }
function g(n){ let s = 0; for (let i = 0; i < n; i++) { let u, v = i; if (u === undefined) s += v; } return s; }
const said = [f(), g(10), eval("var x"), eval("1; var y"), eval("var z; let w = 3; z"), (0, eval)("let q = 1")];
{ class A {} let t; said.push(t, typeof A); }
switch (1) { case 1: function h(){} let k = 3; said.push(k, typeof h); }
const text = JSON.stringify(said.map(x => x === undefined ? "undefined" : x));
if (text !== '[true,45,"undefined",1,"undefined","undefined","undefined","function",3,"function"]') throw new Error(text);
for (const gone of [null, undefined]) {
  let said = "nothing";
  try { String.prototype.indexOf.call(gone, "a"); } catch (e) { said = e.name; }
  if (said !== "TypeError") throw new Error("indexOf of " + gone + ": " + said);
}
