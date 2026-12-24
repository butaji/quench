function target(x) { return x + 1; }
function invoke(x) { return target(x); }
function expectTypeError(action) {
  try { action(); }
  catch (e) {
    if (e instanceof TypeError) return;
    throw e;
  }
  throw new Error("expected TypeError");
}
if (invoke(3) !== 4) throw new Error("ordinary function");
const original = target;
const pair = Proxy.revocable(original, {
  apply(fn, receiver, args) { return fn(args[0]) * 2; }
});
target = pair.proxy;
if (invoke(3) !== 8) throw new Error("proxy apply");
pair.revoke();
expectTypeError(() => invoke(3));
target = new Proxy({}, {});
expectTypeError(() => invoke(3));
target = null;
expectTypeError(() => invoke(3));
target = 0;
expectTypeError(() => invoke(3));
target = original;
if (invoke(3) !== 4) throw new Error("restored function");

const obj = {};
let seen = 0;
const getter = Proxy.revocable(function () { return seen; }, {});
Object.defineProperty(obj, "value", {
  get: getter.proxy,
  set(x) { if (this !== obj) throw new Error("receiver"); seen = x; }
});
obj.value = 19;
if (obj.value !== 19) throw new Error("getter");
getter.revoke();
expectTypeError(() => obj.value);
Object.defineProperty(obj, "empty", { get: undefined, set: undefined });
if (obj.empty !== undefined || Reflect.set(obj, "empty", 1))
  throw new Error("missing accessor");
expectTypeError(() => Object.defineProperty(obj, "bad", { get: 42 }));
// One method call site sees a primitive, a plain object, and callable proxies.
function send(receiver) { return receiver.method(1, 2, 3, 4); }
const receiver = { method: 1 };
expectTypeError(() => send(receiver));
receiver.method = {};
expectTypeError(() => send(receiver));
receiver.method = new Proxy(original, {
  apply(fn, self, args) {
    if (self !== receiver || args.join() !== "1,2,3,4") throw Error("proxy call");
    return fn(args[3]);
  }
});
if (send(receiver) !== 5) throw Error("method proxy");
receiver.method = original;
if (send(receiver) !== 2) throw Error("method restore");
console.log("callee replacement passed");
