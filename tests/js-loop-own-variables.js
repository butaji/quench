// A hot loop keeps its variables to itself while it runs. Whoever can look at them from outside must still see each round.
function same(a, b, what) { if (a !== b) throw new Error(what + ': ' + String(a) + ', expected ' + String(b)); }
const N = 6000;

function thrown() { let i = 0, s = 0; try { for (; i < N; i++) { s += i; if (i === N - 5) throw s; } } catch (e) { return [i, s, e]; } }
function calledThrows(f) { let s = 0, i; try { for (i = 0; i < N; i++) { s += 2; f(i); } } catch (e) { return [i, s]; } return [i, s]; }
function captured() { let s = 0; const read = () => s; let seen = 0; for (let i = 0; i < N; i++) { s += 1; if (read() === s) seen++; } return [seen, s]; }
function written() { let s = 0; const add = () => { s += 3; }; for (let i = 0; i < N; i++) { add(); s -= 1; } return s; }
function perRound() { const fs = []; for (let i = 0; i < N; i++) if (i % 2000 === 0) fs.push(() => i); return fs.map(f => f()).join(); }
function broken() { let last = -1; for (let i = 0; i < N; i++) { if (i % 3 === 0) continue; if (i > N - 10) break; last = i; } return last; }
function nested() { let s = 0; for (let i = 0; i < 80; i++) for (let j = i; j < 80; j++) s += i * j; return s; }
function kinds() { let x = 0; for (let i = 0; i < N; i++) x = i < N / 2 ? x + 1 : x + 0.5; return x; }
function overflow() { let x = 2147483000; for (let i = 0; i < N; i++) x += 1; return x; }
function words() { let x = 0; for (let i = 0; i < N; i++) { x = x + 1; if (i === N - 2) x = 'a' + x; } return x; }
function minusZero() { let x = 1; for (let i = 0; i < N; i++) x = i === N - 1 ? x * -0 : x; return Object.is(x, -0); }
function sloppy() { var s = 0; for (var i = 0; i < N; i++) { eval('s += 1'); } return s + i; }
function args(a) { for (let i = 0; i < N; i++) { a += 1; } return a + arguments[0]; }
function wh(n) { let c = 0; while (n > 1) { n = n % 2 ? 3 * n + 1 : n / 2; c++; } return c; }
function dw() { let i = 0, t = 0; do { t += i; } while (++i < N); return t; }
function* gen() { let s = 0; for (let i = 0; i < N; i++) { s += i; if (i % 3000 === 0) yield s; } return s; }
function returns() { for (let i = 0, s = 0; i < N; i++) { s += i; if (s > 1000000) return [i, s]; } }

for (let round = 0; round < 4; round++) {
  same(thrown().join(), [N - 5, 17973010, 17973010].join(), 'a throw inside the loop');
  same(calledThrows(i => { if (i === N - 7) throw 1; }).join(), [N - 7, 2 * (N - 6)].join(), 'a throw from a called function');
  same(captured().join(), [N, N].join(), 'a closure reads');
  same(written(), 2 * N, 'a closure writes');
  same(perRound(), '0,2000,4000', 'a variable for each round');
  same(broken(), N - 10, 'break and continue');
  same(nested(), 5076540, 'a loop in a loop');
  same(kinds(), 4500, 'an integer that becomes a float');
  same(overflow(), 2147489000, 'past 32 bits');
  same(words(), 'a59991', 'a number that becomes a text');
  same(minusZero(), true, 'minus zero');
  same(sloppy(), 2 * N, 'eval in the loop');
  same(args(1), 2 * (N + 1), 'arguments follows its parameter');
  same(wh(97), 118, 'while');
  same(dw(), N * (N - 1) / 2, 'do while');
  same([...gen()].join(), '0,4501500', 'a generator');
  same(returns().join(), '1414,1000405', 'a return inside the loop');
}
console.log('js-loop-own-variables ok');
