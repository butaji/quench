// A getter on the chain is remembered at its place; replacing it, shadowing it
// and reading through several classes must be seen.
let out = [];
class A { constructor(v) { this.v = v; } get data() { return this.v; } set data(x) { this.v = x * 2; } }
class B extends A { get more() { return this.data + 1; } }
class C extends A { get data() { return super.data * 10; } }
function read(o) { return o.data; }
function sum(os, n) { let s = 0; for (let i = 0; i < n; i++) s = (s + read(os[i % os.length])) % 1000003; return s; }
const os = [new A(1), new B(2), new C(3), { data: 4 }, { x: 1, data: 5 }, Object.create({ get data() { return this === undefined ? -1 : 6; } })];
for (let r = 0; r < 30; r++) sum(os, 3000);
out.push(sum(os, 600), sum([os[0]], 10), sum([os[2]], 10));
os[0].data = 7; out.push(read(os[0]), os[1].more);
Object.defineProperty(A.prototype, "data", { get() { return 100; }, configurable: true });
out.push(read(os[0]), read(os[1]), read(os[2]), sum(os, 6));
Object.defineProperty(A.prototype, "data", { value: 9, configurable: true, writable: true });
out.push(read(os[0]), read(os[1]), read(os[2]));
Object.defineProperty(os[1], "data", { value: 3 }); out.push(read(os[1]));
delete A.prototype.data; out.push(String(read(os[0])), read(os[1]));
A.prototype.data = 11; out.push(read(os[0]));
function mk(k) { function P() {} P.prototype = { get v() { return k; }, w: k }; return new P(); }
let t = 0; for (let i = 0; i < 20000; i++) { const p = mk(i & 7); t += p.v + p.w; } out.push(t);
const text = out.join(" ");
console.log(text === "4800 10 300 14 3 100 100 1000 1215 9 9 90 3 undefined 3 11 140000" ? "js held getter ok" : text);
