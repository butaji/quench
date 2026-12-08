// Block bindings of captured loop iterations defined in place: each iteration's own copy, the dead
// zone before a declaration, const reassignment, and closures that keep each iteration's values.
const checks = [1, 2, 3, 4];
function run(p) {
  let aborted = p < 0;
  let r;
  const seen = [];
  for (const ch of checks) {
    if (aborted) continue;
    const curr = p + ch;
    let _ = curr * 2;
    seen.push(() => curr + _);
    if (r || _ < 0) { r = () => curr + _; } else { const n = curr + 1; if (n === curr) continue; aborted = n > 1e9; }
    _ += 1;
  }
  return seen.reduce((s, f) => s + f(), 0) + (r ? r() : 0);
}
function tdz(k) {
  const out = [];
  for (let i = 0; i < 3; i++) {
    try { out.push(early); } catch (e) { out.push(e.constructor.name); }
    let early = i + k;
    const g = () => early;
    out.push(g());
  }
  return out.join(',');
}
function constWrite() {
  for (const x of [1]) { const y = x; const f = () => y; try { eval('y = 2'); } catch (e) { return e.constructor.name + f(); } }
}
function constAssign() {
  let caught = '';
  for (let i = 0; i < 2; i++) { const c = i; const h = () => c; try { c = 5; } catch (e) { caught += e.constructor.name + h(); } }
  return caught;
}
let s = 0;
for (let i = 0; i < 3000; i++) s += run(i);
const t = [];
for (let i = 0; i < 2000; i++) t.push(tdz(i));
console.log(s, t[0], t[1999], constWrite(), constAssign());
