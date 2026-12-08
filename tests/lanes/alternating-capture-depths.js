// Closures at different depths take turns reading and writing outer captures, with
// per-iteration copies and a dead-zone read, so each activation's linked chain is reused.
function outer(seed) {
  let total = seed;
  const fns = [];
  for (let i = 0; i < 4; i++) {
    let own = i * 10;
    fns.push(function middle(step) {
      const inner = (k) => total + own + k + step;
      own += 1;
      total = (total + inner(step)) % 1000003;
      return inner(0);
    });
  }
  return { fns, read: () => total };
}
let sum = 0;
const a = outer(1), b = outer(2);
for (let n = 0; n < 3000; n++) {
  sum = (sum + a.fns[n % 4](n % 3) + b.fns[(n + 1) % 4](1)) % 1000003;
}
let late;
try { late = (() => { const r = () => hidden; const v = r(); let hidden = 1; return v; })(); }
catch (e) { late = e.constructor.name; }
console.log(sum, a.read() % 1000003, b.read() % 1000003, late);
