// Warmed `+` and relations whose operand pairs leave Number: strings, BigInts, objects with
// valueOf/toString, symbols (which throw), null/undefined and booleans.
function add(a, b) { const t = a + b; return t; }
function addK(a) { const t = a + '-'; return t; }
function sub(a, b) { const t = a - b; return t; }
function lt(a, b) { const t = a < b; return t; }
const calls = [];
const obj = { valueOf() { calls.push('v'); return 40; }, toString() { calls.push('s'); return 'O'; } };
const strOnly = { toString() { calls.push('t'); return 'T'; } };
const inputs = [[1, 2], ['a', 'b'], ['x', 3], [4, 'y'], [1n, 2n], [obj, 2], ['p', obj], [strOnly, 'q'],
  [null, 'n'], [undefined, 1], [true, 1], ['s', true], [2.5, 0.5], [[1, 2], 'z'], [{}, 'w']];
const out = [];
for (let round = 0; round < 300; round++) {
  for (const [a, b] of inputs) {
    const r = [add(a, b), addK(a), typeof a === 'bigint' ? sub(a, b) : sub(+a || 0, +b || 0), lt(a, b)];
    if (round === 299) out.push(r.map(String).join('|'));
  }
}
console.log(out.join('\n'));
console.log(calls.length, calls.slice(0, 12).join(''));
for (const [a, b] of [[Symbol('s'), 'x'], [1n, 1], ['x', Symbol('y')]]) {
  try { add(a, b); console.log('no throw'); } catch (e) { console.log(e.constructor.name); }
}
let acc = ''; for (let i = 0; i < 2000; i++) acc = addK(acc.length > 50 ? '' : acc); console.log(acc.length);
