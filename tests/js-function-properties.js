function check(obj, key, expected, writable, configurable) {
  const d = Object.getOwnPropertyDescriptor(obj, key);
  if (!d || d.value !== expected || d.writable !== writable ||
      d.enumerable || d.configurable !== configurable) throw Error(key);
}
function sample(a, b) { return a + b; }
check(sample, "length", 2, false, true);
check(sample, "name", "sample", false, true);
check(sample, "prototype", sample.prototype, true, false);
check(sample.prototype, "constructor", sample, true, true);
for (const key of ["caller", "arguments"]) {
  const d = Object.getOwnPropertyDescriptor(sample, key);
  if (!d || d.value !== null || d.writable || d.enumerable || d.configurable) throw Error(key);
}
if (sample.toString() !== "function sample(a, b) { return a + b; }") throw Error("source");
function* sequence() { yield 1; }
check(sequence, "prototype", sequence.prototype, true, false);
if (Object.getPrototypeOf(sequence()) !== sequence.prototype) throw Error("generator");
const realm = $262.createRealm();
const fn = realm.evalScript("(function remote(a) { return a; })");
check(fn, "name", "remote", false, true);
if (Object.getPrototypeOf(fn) !== realm.global.Function.prototype) throw Error("realm");
if (fn(42) !== 42) throw Error("call");
console.log("properties ok");
(function callersAndArguments() {
  function same(got, want) { if (got !== want) throw new Error("caller or arguments: " + String(got)); }
  function g() { return g.caller; }
  function h(a, b) { same(g(), h); same(h.arguments.length, 3); same(h.arguments[1], 2); return h.caller; }
  same(h(1, 2, 3), callersAndArguments);
  same(g.caller, null);
  same(g.arguments, null);
  same((function () { "use strict"; return g(); })(), null);
  function outer(x) { return (function () { "use strict"; return outer.arguments[0]; })(); }
  same(outer(7), 7);
  function fails() { throw 1; }
  function caught() { try { fails(); } catch (e) { } return g(); }
  same(caught(), caught);
  function finished() { try { fails(); } finally { return g(); } }
  same(finished(), finished);
  function* made() { yield g(); }
  function drawn() { const it = made(); same(it.next().value, null); return g(); }
  same(drawn(), drawn);
  function shown() { return Object.getOwnPropertyDescriptor(shown, "arguments").value.length; }
  same(shown(1, 2), 2);
})();
