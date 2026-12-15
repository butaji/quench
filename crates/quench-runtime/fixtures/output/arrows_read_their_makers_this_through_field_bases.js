// An arrow's `this.x` compiles to a field read of base `this` with no `LoadThis`; the arrow
// still reads its maker's `this`, so it keeps its maker's environment (WSL's
// `name => this._program.functions.get(name)` read undefined when it did not).
class Checker {
  constructor() { this._program = { functions: new Map([["f", 1]]) }; this.n = 2; }
  check(resolve) { return resolve("f"); }
  visit() { return this.check(name => this._program.functions.get(name)); }
  sum() { return [1, 2].map(x => x + this.n).join(); }
  nested() { return (() => () => this.n * 10)()(); }
}
const c = new Checker();
let out = '';
for (let i = 0; i < 5000; i++) {
  const row = [c.visit(), c.sum(), c.nested()].join();
  if (i % 2500 === 0) out += row + ';';
}
print(out);
// expect: 1,3,4,20;1,3,4,20;
