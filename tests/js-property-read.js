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
check(3, undefined);
check("abc", undefined);
let caught = false;
try { read(null); } catch (e) { caught = e instanceof TypeError; }
if (!caught) throw new Error("missing null receiver error");
console.log("property reads ok");
