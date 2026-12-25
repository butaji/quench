// The length of a typed array is a getter on a prototype: a place in the code that remembers it notices every change.
function eq(a, b, what) { if (a !== b) throw new Error(what + ': ' + a + ' is not ' + b); }
const len = (v) => v.length;
const sum = (v, n) => { let s = 0; for (let i = 0; i < n; i++) s += len(v); return s; };
const TA = Object.getPrototypeOf(Uint8Array.prototype), was = Object.getOwnPropertyDescriptor(TA, 'length');
const u = new Uint8Array(5), f = new Float64Array(7);
eq(sum(u, 1000), 5000, 'uint8'); eq(sum(f, 1000), 7000, 'float64'); eq(sum(u, 10) + sum(f, 10), 120, 'both kinds');
eq(sum([1, 2], 10), 20, 'array'); eq(sum('abc', 10), 30, 'string'); eq(sum({ length: 4 }, 10), 40, 'object'); eq(sum(function (a, b) {}, 10), 20, 'function');
const grown = new ArrayBuffer(4, { maxByteLength: 16 }), over = new Uint8Array(grown);
eq(sum(over, 10), 40, 'follows its buffer'); grown.resize(9); eq(sum(over, 10), 90, 'after the buffer grew');
const own = new Uint8Array(3); eq(sum(own, 10), 30, 'before'); Object.defineProperty(own, 'length', { value: 11 }); eq(sum(own, 10), 110, 'own field'); eq(sum(u, 10), 50, 'the others keep theirs');
Object.defineProperty(TA, 'length', { get() { return 100; }, configurable: true }); eq(sum(u, 10), 1000, 'changed getter'); eq(sum(f, 10), 1000, 'changed getter, other kind');
Object.defineProperty(TA, 'length', was); eq(sum(u, 10), 50, 'put back');
Object.defineProperty(Uint8Array.prototype, 'length', { value: 9, configurable: true }); eq(sum(u, 10), 90, 'nearer prototype'); eq(sum(f, 10), 70, 'the other kind keeps it');
delete Uint8Array.prototype.length; eq(sum(u, 10), 50, 'removed again');
const moved = new Uint8Array(6); eq(sum(moved, 10), 60, 'before the move'); Object.setPrototypeOf(moved, { length: 8 }); eq(sum(moved, 10), 80, 'new prototype');
let bad = ''; try { len(Object.create(u)); } catch (e) { bad = e.name; } eq(bad, 'TypeError', 'not a typed array');
if (typeof structuredClone === 'function') { const g = new Uint8Array(4); eq(sum(g, 10), 40, 'attached'); structuredClone(g.buffer, { transfer: [g.buffer] }); eq(sum(g, 10), 0, 'detached'); }
console.log('js typed length ok');
