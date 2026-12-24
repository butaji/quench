function typeError(f) {
  try { f(); } catch (e) { if (e instanceof TypeError) return; throw e; }
  throw Error("expected TypeError");
}

const root = Object.create(null);
const child = Object.create(root);
root.x = 1;
if (child.x !== 1 || "missing" in child || child.missing !== undefined)
  throw Error("prototype lookup");
if (Reflect.setPrototypeOf(root, child)) throw Error("cycle");
if (!Object.prototype.isPrototypeOf.call(root, child)) throw Error("ancestry");
const keys = [];
for (const k in child) keys.push(k);
if (keys.join() !== "x") throw Error("enumeration");

for (const bad of [undefined, false, 1n, Symbol(), "a".repeat(100) + "b"]) {
  typeError(() => Reflect.setPrototypeOf(root, bad));
  const proxy = new Proxy({}, {getPrototypeOf() { return bad; }});
  typeError(() => Object.prototype.isPrototypeOf.call(root, proxy));
}
const home = {read() { return super.x; }, write(v) { super.x = v; }};
Object.setPrototypeOf(home, null);
typeError(() => home.read());
typeError(() => home.write(3));
Object.setPrototypeOf(home, root);
home.write(3);
if (home.read() !== 1 || home.x !== 3) throw Error("super receiver");
console.log("prototype bounds ok");
