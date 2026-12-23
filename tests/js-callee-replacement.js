function target(x) { return x + 1; }
function invoke(x) { return target(x); }
function expectTypeError() {
  try { invoke(3); }
  catch (e) {
    if (e instanceof TypeError) return;
    throw e;
  }
  throw new Error("expected a non-callable binding");
}
if (invoke(3) !== 4) throw new Error("ordinary function");
const original = target;
const pair = Proxy.revocable(original, {
  apply(fn, receiver, args) { return fn(args[0]) * 2; }
});
target = pair.proxy;
if (invoke(3) !== 8) throw new Error("proxy apply");
pair.revoke();
expectTypeError();
target = new Proxy({}, {});
expectTypeError();
target = null;
expectTypeError();
target = 0;
expectTypeError();
target = original;
if (invoke(3) !== 4) throw new Error("restored function");
console.log("callee replacement passed");
