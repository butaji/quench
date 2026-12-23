// Block variables that share a frame of their function keep the meaning of a frame of their own.
function shadowed(n) {
  let x = 0;
  for (let i = 0; i < n; i++) {
    let k = i * 2;
    { let k = i; x += k; }
    for (let q = 0; q < 2; q++) { let k = q; x += k; }
    x += k;
    try { let z = i; if (i % 7 === 0) throw z; } catch (e) { x += e; }
  }
  return x;
}
console.log(shadowed(100));
function kept() {
  const f = [];
  for (let i = 0; i < 3; i++) { let j = i * 2; f.push(() => i + j); }
  return f.map(g => g()).join();
}
console.log(kept());
function fresh() {
  const r = [];
  { let a = 1; { let b = 2; r.push(a + b); { let a = 5, c = () => a + b; r.push(c()); } } }
  { let a; r.push(a); }
  for (let i = 0; i < 2; i++) { let v; r.push(v); v = i; }
  for (let i = 0; i < 2; i++) { try { r.push(w); let w = i; } catch (e) { r.push(e.name); } }
  switch (1) { case 1: let q = 9; r.push(q); }
  return r.join();
}
console.log(fresh());
function* squares(n) { for (let i = 0; i < n; i++) { let d = i * i; yield d; } }
console.log([...squares(5)].join());
function deep(n) { let s = 0; for (let i = 0; i < n; i++) { let t = deep(n - 1); s += t + i; } return s + 1; }
console.log(deep(6));
console.log((() => { for (let i = 0; i < 3; i++) { let e = eval("i * 10"); if (i == 2) return e; } })());
a: for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) { let m = i + j; if (m == 1) continue a; if (m == 3) break a; console.log(m); }
const nothing = [1, null];
for (let i = 0; i < nothing.length; i++) { const v = nothing[i]; console.log(v === null, v * 3); }
const numbers = [0, -0, 1, -7, 255, 2147483647, -2147483648, 4294967296, 140737488355327, -140737488355328, 0.5, NaN, Infinity, "6", null, undefined, true];
const shown = v => Object.is(v, -0) ? "-0" : String(v);
for (let i = 0; i < numbers.length; i++) {
  const a = numbers[i], r = [a / 2, a / 3, a / 1000, a * 3, a % 8, (a / 2) * 4];
  for (let j = 0; j < numbers.length; j++) { const b = numbers[j]; r.push(a * b, a / b, a % b); }
  console.log(r.map(shown).join());
}
