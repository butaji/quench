const vm = require("node:vm");
Number.prototype.tag = "main";
const a = vm.createContext({outer: Number});
const b = vm.createContext({outer: Number});
vm.runInContext('Number.prototype.tag = "a"', a);
vm.runInContext('Number.prototype.tag = "b"', b);
const probe = new vm.Script(`
  [1, 1.75].map(n => [
    n.constructor === Number, n.constructor === outer,
    Object.getPrototypeOf(n) === Number.prototype, n.tag, n["ta" + "g"]
  ].join(":")).join(" ")
`);
for (const realm of [a, a, b, a]) console.log(probe.runInContext(realm));
vm.runInContext('Object.defineProperty(Number.prototype, "tag", {get() { return this + 1 }})', a);
for (const realm of [a, b, a]) console.log(probe.runInContext(realm));
console.log((1).constructor === Number, (1).tag);
