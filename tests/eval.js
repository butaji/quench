console.log(eval(3), eval(), eval(""), eval("1 + 2"), eval("4; 5; var n;"));
function inherited(n) {
  var x = 3;
  eval("x += n;");
  return eval("x + arguments[0]");
}
function local(n) {
  "use strict";
  eval("var n = 0; function inside() {}");
  return n + " " + typeof inside;
}
function observe() { return eval("this"); }
function lexical(x) { return eval("let x = 3; x;") + x; }
function capture(n) { var x = 4; return eval("(function(){return x+n;})"); }
function strict() {
  "use strict";
  try { eval("a = 0x1; a = 01;"); }
  catch (e) { return e instanceof SyntaxError; }
}
function indirect(x) { var alias = eval; return alias("typeof x"); }
function shadow(eval) { var x = 9; return eval(x); }
console.log(inherited(5), local(8), typeof inside);
console.log(observe() === globalThis, observe.call({a: 2}).a);
console.log(lexical(5), capture(5)(), strict(), typeof a);
console.log(eval("1 + eval('2')"), indirect(10), shadow(function(a){return a*2;}));
function freeze(v) {
  const x = 1, y = 2;
  let runs = 0;
  if (false) x = (++runs) + v;
  try { x = (++runs) + v; } catch (e) { console.log(e instanceof TypeError, runs, x); }
  try { y++; } catch (e) { console.log(e.name, y); }
  try { eval("eval('x += 1')"); } catch (e) { console.log(e.name, x); }
  return eval("let x = 4; x++;") + x;
}
console.log(freeze(8));
const outer = 3;
function nested() {
  const a = 7;
  let count = 0;
  function assign() { a = ++count; }
  try { outer = 9; } catch (e) { console.log(e.name, outer); }
  try { assign(); } catch (e) { console.log(e.name, count, a); }
  { let a = 9; console.log(++a); }
}
nested();
// The getter of a name that only the evaluated text gives one: who stands before it asks too.
function opened() { let made; eval('made = {}; for (const k of ["late"]) Object.defineProperty(made, k, {enumerable: true, get: () => () => 7})'); return made.late(); }
console.log(opened());
