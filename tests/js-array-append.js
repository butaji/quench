// Writing the element after the last one of an array, in every state the array can be in.
'use strict';
const out = [];
const thrown = f => { try { f(); return 'no'; } catch (e) { return e.name; } };
const grow = n => { const a = []; for (let i = 0; i < n; i++) a[i] = i * 2; return a; };
for (const n of [0, 1, 7, 8, 9, 24, 25, 1000]) { const a = grow(n); out.push(a.length === n && a.every((v, i) => v === i * 2)); }
const gap = [1]; gap[3] = 4; out.push(gap.length === 4, 1 in gap, gap[2] === undefined); gap[2] = 3; out.push(gap.length === 4, 2 in gap);
const locked = [1, 2]; Object.defineProperty(locked, 'length', { writable: false });
out.push(thrown(() => { locked[2] = 3; }), locked.length, thrown(() => { locked[1] = 5; }), locked[1]);
const short = [1, 2, 3]; short.length = 1; short[1] = 9; out.push(short.length === 2, short[1] === 9, short[2] === undefined);
const holed = [1, , 3]; Object.defineProperty(holed, 'length', { writable: false }); out.push(thrown(() => { holed[1] = 2; }), holed[1]);
const fixed = Object.preventExtensions([1]); out.push(thrown(() => { fixed[1] = 2; }), fixed.length);
const kin = Object.create(Array.prototype); let seen = 0; Object.defineProperty(kin, '1', { set(v) { seen = v; } });
const heir = Object.setPrototypeOf([1], kin); heir[1] = 7; out.push(seen, heir.length, thrown(() => { heir[0] = 2; }), heir[0]);
const popped = [1, 2, 3]; popped.pop(); popped[2] = 'x'; popped[3] = 'y'; out.push(popped.join());
const want = 'true,true,true,true,true,true,true,true,true,false,true,true,true,TypeError,2,no,5,true,true,true,no,2,TypeError,1,7,1,no,2,1,2,x,y';
console.log(out.join() === want ? 'ok' : out.join());
