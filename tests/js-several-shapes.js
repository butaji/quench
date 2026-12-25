// A place that has met several object shapes reads, writes and calls the right one after it is compiled.
function A(s) { this.a = 1; this.s = s; } A.prototype.m = function () { return 'A' + this.s; };
function B(s) { this.b = 1; this.c = 2; this.s = s; } B.prototype.m = function () { return 'B' + this.s; };
function Base() {} Base.prototype.m = function () { return 'P' + this.s; };
function C(s) { this.s = s; } C.prototype = Object.create(Base.prototype);
const all = [new A(1), new B(2), new C(3)];
const read = o => o.s, write = (o, v) => { o.s = v; }, call = o => o.m();
for (let i = 0; i < 60000; i++) { const o = all[i % 3]; write(o, i % 3 + 1); if (read(o) !== i % 3 + 1) throw 'read'; if (call(o) !== 'ABP'[i % 3] + (i % 3 + 1)) throw 'call'; }
const see = o => { write(o, 7); return read(o) + '|' + call(o); };
const out = all.map(see);
// Shapes the place has not met, and objects that change after it was compiled.
let hits = 0;
out.push(see({ x: 1, s: 0, m() { return 'own' + this.s; } }));
out.push(see({ get s() { return 'got'; }, set s(v) { hits += v; }, m: () => 'arrow' }), hits);
Base.prototype.m = function () { return 'new' + this.s; };
out.push(see(all[2]));
all[1].m = () => 'mine'; out.push(see(all[1]));
delete A.prototype.m; Object.prototype.m = () => 'root'; out.push(see(all[0])); delete Object.prototype.m;
out.push(see(Object.assign(Object.freeze(new B(5)) && new B(5), {})));
const cold = Object.freeze(new B(5)); write(cold, 9); out.push(cold.s);
try { read(null); } catch (e) { out.push(e.constructor.name); }
out.push(read('text') === undefined);
const want = '["7|A7","7|B7","7|P7","7|own7","got|arrow",7,"7|new7","7|mine","7|root","7|B7",5,"TypeError",true]';
if (JSON.stringify(out) !== want) throw new Error(JSON.stringify(out));
console.log('js-several-shapes ok');
