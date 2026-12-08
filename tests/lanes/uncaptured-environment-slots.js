// Captured bindings of frames whose environment exists only on some paths: reads and writes before a
// closure is made, dead-zone reads, sloppy `arguments` aliasing, a function's own name, loop `let`s.
function lazy(n, make) {
  let total = 0, label = 'x';
  for (let i = 0; i < n; i++) { total += i; label = label.length > 3 ? 'x' : label + 'y'; }
  if (make) return () => total + label;
  return total + label;
}
function tdz(early) {
  try { if (early) return x; } catch (e) { return e.constructor.name; }
  let x = 7; const f = () => x; return f();
}
function sloppy(a) { var g = () => a; arguments[0] = 'mapped'; a = a + '!'; return [a, arguments[0], g()].join(); }
const named = function self(n) { const keep = () => self; try { self = 1; } catch (e) { return 'threw'; } return typeof keep(); };
function strictNamed() { 'use strict'; const f = function me() { const k = () => me; try { me = 2; } catch (e) { return e.constructor.name; } return 'no'; }; return f(); }
function loops() { const fs = []; for (let i = 0; i < 3; i++) { let j = i * 2; if (i === 1) fs.push(() => i + j); j++; } return fs.map(f => f()).join(); }
function swap(n) { let a = 1, b = 2; for (let k = 0; k < n; k++) { const t = a; a = b; b = t + b; } if (n < 0) return () => a; return a + ',' + b; }
const out = [];
for (let r = 0; r < 400; r++) {
  const row = [lazy(r % 7, false), lazy(r % 5, true)(), tdz(r % 2 === 0), sloppy('s' + (r % 3)), named(r), strictNamed(), loops(), swap(r % 9)];
  if (r > 396) out.push(row.join('|'));
}
console.log(out.join('\n'));
