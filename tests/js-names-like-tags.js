function outer() {
  const kept = [];
  for (let i = 0; i < 3; i++) { let word = "w" + i; function Ident(x) { return word + x; } kept.push(Ident); }
  for (let i = 0; i < 3; i++) { let word = "v" + i; kept.push(function Later(x) { return x ? Later(0) + i : word; }); }
  for (let i = 0; i < 2; i++) { let word = "u" + i; class Class { Call() { return word + i; } } kept.push(() => new Class().Call()); }
  { let word = "t"; kept.push(function Call(eval_) { Labeled: for (;;) { break Labeled; } return word + eval_; }); }
  return kept.map((f) => f(1)).join();
}
const got = outer();
if (got !== "w01,w11,w21,v00,v11,v22,u00,u11,t1") throw new Error("names like tags: " + got);
const long = (() => {
  "use strict";
  let count = 0;
  function counter(step) {
    function add(by, { twice = false } = {}) { count += twice ? by * 2 : by; return typeof this === "undefined" ? count : "sloppy, which is wrong here, as the outer function is strict"; }
    const later = (by) => { const arrow = () => { count += by; return [count, add.length, add.toString().slice(0, 12), new Error("x") instanceof Error]; }; return arrow(); };
    return [add(step), add(step, { twice: true }), later(5)];
  }
  function* pause(n) { for (let i = 0; i < n; i++) { const back = yield i * 2; if (back) return "ended early with " + back + " after " + i; } return "ended by itself after all of them"; }
  const p = pause(4); p.next(); p.next();
  return JSON.stringify([counter(1), counter(2), p.next("stop").value, count]);
})();
if (long !== '[[1,3,[8,1,"function add",true]],[10,14,[19,1,"function add",true]],"ended early with stop after 1",19]') throw new Error("read again: " + long);
for (const bad of ["function f(){ function g(){ let abc = 1; let abc = 2; return 'some padding text that makes the function long enough to be put aside by the reader, or so it should'; } }",
  "function f(){ 'use strict'; function g(){ with (Math) { return 'some padding text that makes the function long enough to be put aside by the reader, or so it should'; } } }",
  "function f(){ return () => { break; return 'some padding text that makes the function long enough to be put aside by the reader, or so it should, for sure'; } }"]) {
  let threw = false; try { new Function(bad); } catch (e) { threw = e instanceof SyntaxError; }
  if (!threw) throw new Error("no early error: " + bad);
}
const holder = (cb) => function held() { const padding = "padding padding padding padding padding padding padding padding padding padding padding"; if (cb) { return cb; } };
if (holder(4)() !== 4) throw new Error("a waiting function keeps what it names");
function sternly() { "use strict"; const padding = "padding padding padding padding padding padding padding padding padding padding padding"; return padding; }
if (sternly.hasOwnProperty("caller")) throw new Error("a waiting function keeps that it is strict");
