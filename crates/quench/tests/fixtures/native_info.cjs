function check(f, length, name) {
  for (const [key, value] of [["length", length], ["name", name]]) {
    const d = Object.getOwnPropertyDescriptor(f, key);
    if (d.value !== value || d.writable || d.enumerable || !d.configurable)
      throw new Error("wrong descriptor for " + key);
  }
}

const callbacks = [];
function capture(resolve, reject) {
  callbacks.push(resolve, reject);
  resolve(42);
}

check(console.log, 0, "log");
check(queueMicrotask, 1, "queueMicrotask");
new Promise(capture).then(console.log);
Object.defineProperty(callbacks[0], "name", {value: "replaced"});
delete callbacks[0].length;
new Promise(capture);
for (let i = 1; i < callbacks.length; ++i) check(callbacks[i], 1, "");
check(console.log, 0, "log");
console.log(callbacks[0].name, Object.hasOwn(callbacks[0], "length"), callbacks.length);
