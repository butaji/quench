const methods = [
  [Object.getOwnPropertyDescriptor(Map.prototype, "size").get, true],
  [Map.prototype.clear, false],
  [Map.prototype.get, false],
  [Map.prototype.has, false],
  [Map.prototype.set, false],
  [Map.prototype.delete, false],
  [Map.prototype.forEach, false],
  [Map.prototype.keys, false],
  [Map.prototype.values, false],
  [Map.prototype.entries, false],
  [Map.prototype[Symbol.iterator], false]
];
let okay = true;
for (const [method, getter] of methods) {
  for (const receiver of [undefined, null, 0, "x", {}, new Set()]) {
    try {
      if (getter) method.call(receiver);
      else method.call(receiver, "k", 1);
      okay = false;
    } catch (e) {
      if (!(e instanceof TypeError)) okay = false;
    }
  }
}
const m = new Map([["a", 1]]);
console.log(okay, m.get("a"), m.has("a"), m.size, [...m.keys()][0]);
