function write(o, value) { o.x = value; }
function check(o, expected) {
  if (o.x !== expected) throw new Error("incorrect property write");
}

const a = {x: 0};
const b = {y: 0, x: 1};
for (let i = 0; i < 10; ++i) write(i % 2 ? a : b, i);
check(a, 9);
check(b, 8);

delete b.x;
write(b, 10);
check(b, 10);
Object.defineProperty(b, "x", {
  set(value) { this.y = value; },
  get() { return this.y; },
  configurable: true
});
write(b, 11);
check(b, 11);
const child = Object.create(b);
write(child, 12);
check(child, 12);
check(b, 11);

Object.defineProperty(a, "x", {writable: false});
write(a, 13);
check(a, 9);
console.log("property writes ok");
