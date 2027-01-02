// What is asked of the last match, of a library function's length, and of the global object as of any object.
(function () {
  /b(.)(d)?/.test("abcde");
  console.log(RegExp.$1, RegExp.$2, RegExp.$3 === "", RegExp.leftContext, RegExp.rightContext, RegExp.lastParen, RegExp.input);
  /zzz/.test("q");
  console.log(RegExp.$1, RegExp.lastMatch);
  "x1y2".replace(/([a-z])\d/g, "-");
  console.log(RegExp.$1, RegExp.lastMatch);
  const o = { $1: 4, input: 5 };
  console.log(o.$1, o.input);
})();
(function () {
  console.log(Math.sin.length, Math.pow.length, Math.max.length, parseInt.length, "".slice.length, [].pop.length, [].push.length, [].splice.length, (() => 1).call.length, (() => 1).apply.length);
  const own = [x => x, Math.sin, (a, b) => a];
  console.log(own.map(f => f.length).join());
  const t = toString;
  console.log(typeof t, toString.call([]));
})();
class Stack { heap; static#open = !1; static make() { Stack.#open = !0; const s = new Stack; Stack.#open = !1; return s; } constructor() { if (!Stack.#open) throw new TypeError("use make"); this.heap = []; } }
try { new Stack; } catch (e) { console.log(e.message); }
console.log(Stack.make().heap.length);
