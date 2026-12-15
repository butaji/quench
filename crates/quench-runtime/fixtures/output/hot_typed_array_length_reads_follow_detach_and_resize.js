// A hot `length` read answers from the typed view cache while the view epoch holds;
// detaching (`transfer`) and resizing end it, and a length-tracking view never caches.
const out = [];
const buf = new ArrayBuffer(64);
const a = new Uint16Array(buf);
let sum = 0;
for (let i = 0; i < 5000; i++) { sum += a.length; a[i % a.length] = i; }
out.push(sum, a.length);
const moved = buf.transfer(128);
out.push(a.length, a.byteLength, new Uint16Array(moved).length);
const rab = new ArrayBuffer(16, { maxByteLength: 64 });
const t = new Uint8Array(rab);
let s2 = 0;
for (let i = 0; i < 3000; i++) { s2 += t.length; t[0] = i; }
rab.resize(48);
out.push(s2, t.length);
const fixed = new Uint8Array(rab, 8, 4);
for (let i = 0; i < 3000; i++) { s2 += fixed.length; fixed[0] = 1; }
rab.resize(10);
out.push(s2, fixed.length);
print(out.join(','));
// expect: 160000,32,0,0,64,48000,48,60000,0
