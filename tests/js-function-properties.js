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
  if (!d || d.value !== null || d.writable || d.enumerable) throw Error(key);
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
