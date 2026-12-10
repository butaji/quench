// keyed reads the lane now answers in place: absent, inherited, symbol, holes, getters, proxies, strings, typed arrays
const P = { inh: 5 }; const o = Object.create(P); o.own = 1; o[Symbol.for('s')] = 2;
Object.defineProperty(o, 'g', { get() { return 'G'; } });
const px = new Proxy({}, { get: (_t, k) => 'p' + String(k) });
const arr = [1, , 3]; Array.prototype[1] = 'proto';
const keys = ['own', 'inh', 'absent', 'g', Symbol.for('s'), '1', 1, 'length', 'toString'];
const out = [];
function rd(b, k) { return b[k]; }
for (let n = 0; n < 3000; n++) {
  for (const k of keys) { const v = rd(o, k); if (n === 2999) out.push(typeof v === 'function' ? 'fn' : String(v)); }
  const a = rd(arr, 1), s = rd('abc', 1), t = rd(new Uint8Array([7, 8]), 1), p = rd(px, 'q'), m = rd(new Map(), 'size');
  if (n === 2999) out.push(a, s, t, p, m);
}
delete Array.prototype[1];
P.inh = 6; out.push(rd(o, 'inh')); Object.defineProperty(P, 'late', { get() { return 'L'; } }); out.push(rd(o, 'late'));
console.log(out.join(' '));
