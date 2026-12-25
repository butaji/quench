// A compiled call keeps a prototype's methods as fixed values; every way to change one is seen at once.
const wrong = [];
const same = (name, got, want) => { if (got !== want) wrong.push(name + ": " + got + " instead of " + want); };
const run = (o, n) => { let s = 0; for (let i = 0; i < n; i++) s += o.step(i & 3); return s; };
const HOT = 30000, SUM = HOT * 1.5;

class A { step(n) { return this.add(n); } add(n) { return n; } }
class B extends A { add(n) { return n + 1; } }
const a = new A(), b = new B();
same("base", run(a, HOT), SUM);
same("subclass", run(b, HOT), SUM + HOT);
same("base again", run(a, HOT), SUM);

A.prototype.add = function (n) { return n + 2; };
same("replaced", run(a, HOT), SUM + 2 * HOT);
same("own method stays", run(b, HOT), SUM + HOT);
delete B.prototype.add;
same("deleted", run(b, HOT), SUM + 2 * HOT);
B.prototype.step = (n) => 1;
same("covered", run(b, HOT), HOT);

function P() {} P.prototype.step = function (n) { return n; };
const p = new P();
same("function", run(p, HOT), SUM);
let turn = 0;
P.prototype.step = function (n) { if (++turn === 10) P.prototype.step = () => 5; return 0; };
same("replaced while running", run(p, 20), 50);
Object.defineProperty(P.prototype, "step", { get() { return () => 7; }, configurable: true });
same("getter", run(p, 100), 700);
Object.defineProperty(P.prototype, "step", { value: () => 8, writable: false, configurable: true });
same("read only", run(p, HOT), 8 * HOT);
P.prototype.step = () => 9;
same("read only stays", run(p, 100), 800);

const q = Object.create({ step: (n) => 3 });
same("literal", run(q, HOT), 3 * HOT);
Object.setPrototypeOf(q, { step: (n) => 4 });
same("other prototype", run(q, HOT), 4 * HOT);
q.step = () => 6;
same("own property", run(q, 100), 600);

class F { step(n) { return n; } }
const f = new F();
run(f, HOT);
Object.freeze(F.prototype);
F.prototype.step = () => 1;
same("frozen", run(f, 4), 6);
same("names", Object.getOwnPropertyNames(F.prototype).join(), "constructor,step");
const d = Object.getOwnPropertyDescriptor(F.prototype, "step");
same("descriptor", [d.writable, d.enumerable, d.configurable].join(), "false,false,false");

class G { step(n) { return this.k; } }
G.prototype.k = 2;
const g = new G();
same("data on the prototype", run(g, HOT), 2 * HOT);
G.prototype.k = 3;
same("data changed", run(g, HOT), 3 * HOT);
G.prototype.other = 1;
same("name added", run(g, HOT), 3 * HOT);

if (wrong.length) throw new Error(wrong.join("\n"));
console.log("js-kept-methods ok");
