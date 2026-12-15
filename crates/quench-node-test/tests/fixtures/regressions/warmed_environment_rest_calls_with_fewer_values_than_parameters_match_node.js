function outer() {
  function r(a, b, ...m) {
    const f = () => m.length + (a === undefined ? 0 : 1) + (b === undefined ? 0 : 10);
    return f();
  }
  let sum = 0;
  for (let i = 0; i < 3000; i++) sum += r() + r(1) + r(1, 2) + r(1, 2, 3, 4);
  return sum;
}
console.log(outer());
const o = { r(a, b, ...m) { const g = () => m; return g().length + (b ?? 0); } };
let t = 0;
for (let i = 0; i < 3000; i++) t += o.r(i) + o.r.call(o) + o.r.apply(o, [1]) + o.r(1, 2, 3);
console.log(t);
