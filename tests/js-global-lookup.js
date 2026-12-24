const root = globalThis;
const oldProto = Object.getPrototypeOf(root);
let reads = 0;
function read() { return globalLookupProbe; }
Object.defineProperty(root, "globalLookupProbe", {
  configurable: true,
  get() {
    if (this !== root) throw Error("wrong global receiver");
    return ++reads;
  }
});
if (read() !== 1 || read() !== 2) throw Error("cached getter");
Object.defineProperty(root, "globalLookupProbe", {
  configurable: true,
  get() {
    delete root.globalLookupProbe;
    root.globalLookupProbe = 42;
    if (read() !== 42) throw Error("stale reentrant read");
    return 41;
  }
});
if (read() !== 41 || read() !== 42) throw Error("getter replaced itself");
Object.defineProperty(root, "globalLookupProbe", { configurable: true, set(v) {} });
if (read() !== undefined) throw Error("setter-only global");
delete root.globalLookupProbe;
if (typeof globalLookupProbe !== "undefined") throw Error("stale binding");
const proto = Object.create(oldProto);
Object.defineProperty(proto, "globalLookupProbe", {
  get() {
    if (this !== root) throw Error("inherited receiver");
    Object.defineProperty(root, "globalLookupProbe", {value: 42, configurable: true});
    return 41;
  }
});
Object.setPrototypeOf(root, proto);
try {
  if (read() !== 41 || read() !== 42) throw Error("stale miss");
} finally {
  Object.setPrototypeOf(root, oldProto);
  delete root.globalLookupProbe;
}
const middle = Object.create(oldProto);
const inherited = Object.create(middle);
Object.setPrototypeOf(root, inherited);
try {
  middle.globalLookupProbe = undefined;
  if (read() !== undefined) throw Error("undefined inherited binding");
  middle.globalLookupProbe = 12;
  if (read() !== 12) throw Error("inherited data");
  for (let i = 0; i < 1024; i++) middle["inheritedKey" + i] = i;
  if (read() !== 12 || inheritedKey1023 !== 1023) throw Error("inherited dictionary");
  delete middle.globalLookupProbe;
  if (typeof globalLookupProbe !== "undefined") throw Error("missing after delete");
  let threw = false;
  try { read(); } catch (e) { threw = e instanceof ReferenceError; }
  if (!threw) throw Error("missing inherited binding");
  let calls = "";
  const traps = new Proxy({globalLookupProbe: 31}, {
    has(t, key) {
      if (key !== "globalLookupProbe") return Reflect.has(t, key);
      calls += "h";
      if (calls === "hgh") t[key] = 32;
      return true;
    },
    get(t, key, recv) {
      if (key !== "globalLookupProbe") return Reflect.get(t, key, recv);
      if (recv !== root) throw Error("proxy receiver");
      calls += "g";
      return Reflect.get(t, key, recv);
    }
  });
  Object.setPrototypeOf(middle, traps);
  if (read() !== 31 || read() !== 32 || calls !== "hghg") throw Error("proxy lookup order " + calls);
} finally {
  Object.setPrototypeOf(root, oldProto);
  delete root.globalLookupProbe;
}
root.globalLookupProbe = 17;
for (let i = 0; i < 1024; i++) root["globalGrowth" + i] = i;
if (read() !== 17 || globalGrowth1023 !== 1023) throw Error("dictionary growth");
delete root.globalLookupProbe;
root.globalLookupProbe = 23;
if (read() !== 23) throw Error("replaced after growth");
delete root.globalLookupProbe;
for (let i = 0; i < 1024; i++) delete root["globalGrowth" + i];
console.log("global lookup ok");
