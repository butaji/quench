function target(x) { return x + 1; }
function invoke(x) { return target(x); }
if (invoke(1) !== 2) throw Error("initial");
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
console.log("globals ok");
