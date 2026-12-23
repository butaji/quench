function read(o) { return o.x; }
function check(o, expected) {
  if (read(o) !== expected) throw new Error("incorrect property value");
}
const proto = {x: 2};
const obj = Object.create(proto);
check(obj, 2);
check(obj, 2);
proto.x = 3;
check(obj, 3);
obj.x = 4;
check(obj, 4);
delete obj.x;
check(obj, 3);

Object.defineProperty(proto, "x", {
  get() { return this.y; },
  configurable: true
});
obj.y = 5;
check(obj, 5);
obj.y = 6;
check(obj, 6);
delete proto.x;
check(obj, undefined);
Object.setPrototypeOf(obj, {x: 7});
check(obj, 7);
check(new Proxy(obj, {get() { return 8; }}), 8);
const grandparent = {x: 9};
const parent = Object.create(grandparent);
const leaf = Object.create(parent);
check(leaf, 9);
check(leaf, 9);
parent.x = 10;
check(leaf, 10);
delete parent.x;
check(leaf, 9);
Object.defineProperty(grandparent, "x", {
  get() { return this.y; },
  configurable: true
});
leaf.y = 11;
check(leaf, 11);
Object.setPrototypeOf(parent, {x: 12});
check(leaf, 12);
check(3, undefined);
check("abc", undefined);
let caught = false;
try { read(null); } catch (e) { caught = e instanceof TypeError; }
if (!caught) throw new Error("missing null receiver error");
const base = Object.getPrototypeOf(globalThis);
const inherited = Object.create(base);
Object.defineProperty(inherited, "inheritedGlobal", {
  get() { return this === globalThis ? 17 : 0; }
});
Object.setPrototypeOf(globalThis, inherited);
if (inheritedGlobal !== 17) throw Error("global receiver");
Object.setPrototypeOf(globalThis, base);
if (typeof inheritedGlobal !== "undefined") throw Error("inherited global survived removal");
console.log("property reads ok");
