// Fixed built-ins run in place in compiled code: every kind of argument, and a replaced built-in must still be seen.
const out = [], show = v => Object.is(v, -0) ? '-0' : String(v);
const odd = [0, -0, 1, -1, 2.5, -2.5, 0.5, -0.5, 0.49999999999999994, 1e300, -1e300, NaN, Infinity, -Infinity, 140737488355327, -140737488355328, 140737488355328, 4503599627370497.5, 2147483648, -2147483649, 4294967295, '7', '-3.7', 'x', null, undefined, true, [], [5], {}, { valueOf() { return -9.5; } }];
const one = { abs: x => Math.abs(x), ceil: x => Math.ceil(x), floor: x => Math.floor(x), round: x => Math.round(x), sqrt: x => Math.sqrt(x), trunc: x => Math.trunc(x) };
const two = { imul: (a, b) => Math.imul(a, b), max: (a, b) => Math.max(a, b), min: (a, b) => Math.min(a, b) };
function warm(f, n) { let s = 0; for (let i = 0; i < n; i++) s += f(i & 1 ? i / 4 : i - 500, 7); return s; }
for (let round = 0; round < 3; round++) {
  for (const k in one) { out.push(k, show(warm(one[k], 60000))); for (const v of odd) out.push(show(one[k](v))); }
  for (const k in two) { out.push(k, show(warm(two[k], 60000))); for (const v of odd) for (const w of odd) out.push(show(two[k](v, w))); }
}
out.push(show(Math.max()), show(Math.min()), show(Math.max(3)), show(Math.min('4')), show(Math.max(1, 2, 3.5)), show(Math.min(1, '0', -0)), show(Math.imul(5)), show(Math.abs()), show(Math.floor()));
const throws = f => { try { return show(f()); } catch (e) { return e.constructor.name; } };
for (const k in one) out.push(throws(() => one[k](1n)), throws(() => one[k](Symbol())));
for (const k in two) out.push(throws(() => two[k](1n, 1)), throws(() => two[k](1, Symbol())));
let order = ''; Math.max({ valueOf() { order += 'a'; return 1; } }, { valueOf() { order += 'b'; return NaN; } }, { valueOf() { order += 'c'; return 3; } }); Math.imul({ valueOf() { order += 'd'; return 1; } }, { valueOf() { order += 'e'; return 2; } }); out.push(order);
out.push(Object.getOwnPropertyNames(Math).sort().slice(0, 12).join(), Math.max.length, Math.abs.length, Math.abs.name, 'prototype' in Math.floor, throws(() => new Math.abs(1)), Math.abs.call(null, -3), Math.max.apply(null, [1, 9, 4]));
const real = Math.floor; Math.floor = x => 'mine' + x; out.push(one.floor(2.5)); warm(one.floor, 10); Math.floor = Math.ceil; out.push(one.floor(2.5)); Math.floor = real; out.push(one.floor(2.5));
let h = 0; const text = out.join('|'); for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) | 0;
console.log(out.length, h); console.log(out.slice(0, 40).join(' ')); console.log(out.slice(-40).join(' '));
