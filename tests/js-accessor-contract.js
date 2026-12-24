function mustThrowTypeError(f) {
  try { f(); } catch (e) { if (e instanceof TypeError) return; throw e; }
  throw Error("missing TypeError");
}

const proto = {};
const obj = Object.create(proto);
for (const bad of [null, 0, false, {}, new Proxy({}, {})]) {
  mustThrowTypeError(() => Object.defineProperty(proto, "x", {get: bad}));
  mustThrowTypeError(() => Reflect.defineProperty(proto, "x", {set: bad}));
}
let conversions = 0;
const key = {toString() { conversions++; return "legacy"; }};
mustThrowTypeError(() => proto.__defineGetter__(key, undefined));
mustThrowTypeError(() => proto.__defineSetter__(key, {}));
if (conversions !== 0) throw Error("key converted before validation");
proto.__defineGetter__(key, function () { return this.value; });
proto.__defineSetter__(key, function (v) { this.value = v; });
obj.legacy = 13;
if (conversions !== 2 || obj.legacy !== 13) throw Error("legacy accessors");

let calls = 0;
const handler = {
  apply(target, receiver, args) {
    if (receiver !== obj) throw Error("wrong receiver");
    calls++;
    if (args.length === 0) return receiver.value;
    if (args.length !== 1) throw Error("wrong arity");
    receiver.value = args[0];
  }
};
const pair = Proxy.revocable(function () {}, handler);
Object.defineProperty(proto, "x", {set: pair.proxy, configurable: true});
obj.x = 17;
if (obj.x !== undefined || calls !== 1) throw Error("absent getter");
Object.defineProperty(proto, "x", {get: pair.proxy});
if (obj.x !== 17 || calls !== 2) throw Error("getter");
obj.x = 23;
if (obj.x !== 23 || calls !== 4) throw Error("preserved setter");
pair.revoke();
mustThrowTypeError(() => obj.x);
mustThrowTypeError(() => { obj.x = 9; });
Object.defineProperty(proto, "x", {get: undefined, set: undefined});
if (obj.x !== undefined || Reflect.set(obj, "x", 1)) throw Error("absent pair");
mustThrowTypeError(() => { "use strict"; obj.x = 1; });
console.log("accessors ok");
