const a = new Uint8Array(2);
const proto = Object.create(Uint8Array.prototype);
Object.setPrototypeOf(a, proto);
const symbol = Symbol();
const blocked = ["-0", "-1", "1.5", "2", "NaN", "Infinity", "4294967295"];
const inherited = ["01", "2.0", "+1", "foo", symbol];
for (const k of blocked.concat(inherited)) {
  Object.defineProperty(proto, k, {get() { throw Error("unexpected getter"); }});
}
for (const k of [0, "1", ...inherited]) {
  if ((k in a) !== true || Reflect.has(a, k) !== true) throw Error("missing key");
}
for (const k of blocked) {
  if ((k in a) !== false || Reflect.has(a, k) !== false || a[k] !== undefined)
    throw Error("inherited numeric key");
}
a[0] = 257;
a[2] = 3;
if (a[0] !== 1 || a[2] !== undefined) throw Error("indexed write");
let probes = 0;
const proxy = new Proxy(a, {has(t, k) { probes++; return Reflect.has(t, k); }});
if (!(1 in proxy) || 2 in proxy || probes !== 2) throw Error("proxy");
console.log("typed membership ok");
