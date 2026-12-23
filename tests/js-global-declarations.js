// A fixed function can reuse a configurable built-in's existing entry.
function parseInt(n) { return n + 1; }
function useReplacedBuiltin(n) { return parseInt(n); }
const attrs = Object.getOwnPropertyDescriptor(globalThis, "parseInt");
if (attrs.configurable || !attrs.enumerable || !attrs.writable || useReplacedBuiltin(3) !== 4)
  throw Error("built-in declaration");
Object.defineProperty(globalThis, "parseInt", {value: n => n * 3});
if (useReplacedBuiltin(4) !== 12) throw Error("built-in invalidation");
function target(x) { return x + 1; }
function invoke(x) { return target(x); }
if (invoke(1) !== 2) throw Error("initial");
const other = $262.createRealm();
other.evalScript("function target(x) { return x + 20; }");
if (other.global.target(1) !== 21 || invoke(1) !== 2) throw Error("cross-realm name");
$262.evalScript("function target(x) { return x + 10; }");
if (invoke(1) !== 11) throw Error("replacement");
$262.evalScript("var target;");
if (invoke(2) !== 12) throw Error("var");
Object.defineProperty(globalThis, "changed", {
  configurable: true, get() { throw Error("read getter"); }
});
$262.evalScript("function changed() { return 42; }");
const d = Object.getOwnPropertyDescriptor(globalThis, "changed");
if (d.configurable || !d.writable || !d.enumerable || d.value() !== 42) throw Error("descriptor");
Object.defineProperty(globalThis, "locked", { value: 7 });
let rejected = false;
try {
  $262.evalScript("function unused() {} function locked() {}");
} catch (e) {
  rejected = e instanceof TypeError;
}
if (!rejected || "unused" in globalThis || locked !== 7) throw Error("partial declaration");
(0, eval)("function viaEval() { return 1; } function viaEval() { return 2; }");
if (viaEval() !== 2 || !delete globalThis.viaEval) throw Error("eval declaration");
(0, eval)("function viaEval() { return 3; }");
if (globalThis.viaEval() !== 3 || !delete globalThis.viaEval) throw Error("eval redeclaration");
$262.evalScript("function viaEval() { return 4; }");
if (globalThis.viaEval() !== 4) throw Error("script redeclaration");
// A nested run inherits the parser while keeping its own lexical bindings.
const child = $262.createRealm();
child.evalScript("let childValue = 40;");
if (child.evalScript("Function('return childValue + 2')()") !== 42 || typeof childValue !== "undefined")
  throw Error("nested script realm");
if ($262.evalScript("viaEval()") !== 4) throw Error("primary realm restore");
let parentValue = 40;
if ($262.evalScript("parentValue += 2") !== 42 || parentValue !== 42 || child.evalScript("typeof parentValue") !== "undefined")
  throw Error("primary lexical table");
console.log("globals ok");
