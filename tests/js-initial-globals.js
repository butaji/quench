if (typeof unseenGlobal !== "undefined") throw Error("soft global read");
let missing = false;
try { unseenGlobal; } catch (e) { missing = e instanceof ReferenceError; }
if (!missing) throw Error("missing global read");
globalThis.changingGlobal = 1;
if (changingGlobal !== 1) throw Error("initial global");
for (let i = 1; i <= 3; i++) {
  if (changingGlobal !== i) throw Error("stale loop binding");
  delete globalThis.changingGlobal;
  globalThis.changingGlobal = i + 1;
}
delete globalThis.changingGlobal;

(() => {
  const locked = Object.getOwnPropertyNames(globalThis).filter(
    name => !Object.getOwnPropertyDescriptor(globalThis, name).configurable
  ).sort();
  if (!Object.isExtensible(globalThis) || locked.join() !== "Infinity,NaN,undefined")
    throw Error("initial globals: " + locked);
  if (!Number.isNaN(NaN) || Infinity !== 1 / 0 || undefined !== void 0)
    throw Error("constant values");
  globalThis.later = 7;
  function readLater() { return later; }
  if (readLater() !== 7) throw Error("global property");
  $262.evalScript("let later = 1;");
  if (readLater() !== 1 || globalThis.later !== 7)
    throw Error("lexical binding must shadow cached property");
  const other = $262.createRealm();
  other.evalScript("let loopGlobal = 40;");
  const remote = other.evalScript("(function () { return loopGlobal; })");
  globalThis.loopGlobal = 5;
  let total = 0;
  for (let i = 0; i < 4; i++) {
    if (i === 2) $262.evalScript("let loopGlobal = 9;");
    total += loopGlobal + remote();
  }
  if (total !== 188 || globalThis.loopGlobal !== 5)
    throw Error("repeated read lost its lexical realm");
  let rejected = false;
  try { $262.evalScript("var later;"); }
  catch (e) { rejected = e instanceof SyntaxError; }
  if (!rejected) throw Error("reused initial scope");
  console.log("initial globals ok");
})();
