// ++ and -- give what + 1 and - 1 give, also where a whole number stops fitting a small word and at 2^53.
const starts = [0, -1, 1, 140737488355326, 140737488355327, 140737488355328, -140737488355327, -140737488355328, -140737488355329, 2147483647, -2147483648,
  9007199254740990, 9007199254740991, 9007199254740992, -9007199254740990, -9007199254740991, -9007199254740992, 1.5, -0.5, NaN, Infinity, 1e300];
let bad = 0;
for (const s of starts) {
  let a = s, b = s, c = s, d = s;
  const post = a++; const pre = ++b; c--; --d;
  if (!Object.is(post, s)) { bad++; console.log('post', s, post); }
  if (!Object.is(a, s + 1) || !Object.is(pre, s + 1) || !Object.is(b, a)) { bad++; console.log('up', s, a, pre); }
  if (!Object.is(c, s - 1) || !Object.is(d, c)) { bad++; console.log('down', s, c, d); }
}
let z = -1; z++; let m = 1; m--; let n = -0; n++; let k = -0; k--;
if (!Object.is(z, 0) || !Object.is(m, 0) || n !== 1 || k !== -1) { bad++; console.log('zero', 1 / z, 1 / m, n, k); }
let g = 10n; g++; g--; g--; if (g !== 9n) { bad++; console.log('big', g); }
let t = '7'; t++; let u; u++; let w = null; w--; if (t !== 8 || u === u || w !== -1) { bad++; console.log('convert', t, u, w); }
console.log(bad === 0 ? 'ok' : 'bad ' + bad);
const product = (a, b) => a * b
const edges = [0, -0, 1, -1, 2, 8388607, 8388608, -8388608, -8388609, 16777216, 140737488355327, -140737488355328, 9007199254740991]
for (let round = 0; round < 40; round++) for (const a of edges) for (const b of edges) if (round === 39) { const p = product(a, b); console.log(String(a), String(b), String(p), Object.is(p, -0)) } else product(a, b)
