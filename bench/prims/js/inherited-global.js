const root = globalThis, prev = Object.getPrototypeOf(root);
let proto = Object.create(prev);
proto.inheritedValue = 7;
for (let i = 0; i < 8; ++i) proto = Object.create(proto);
Object.setPrototypeOf(root, proto);
function readMany(n) {
  let sum = 0;
  for (let i = 0; i < n; ++i) sum += inheritedValue;
  return sum;
}
try {
  if (readMany(2000000) !== 14000000) throw Error("lost inherited value");
} finally { Object.setPrototypeOf(root, prev); }
console.log("ok");
