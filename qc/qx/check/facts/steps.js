class Point {
  constructor(x, y) { this.x = x; this.y = y }
  add(n) { this.x = this.x + n; this.y = this.y + this.x % 7; return this.y }
}
function count(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + i % 3; return s }
function fields(p, n) { for (let i = 1; i <= n; i++) { p.x = p.x + i; p.y = p.y + p.x % 7 } return p.y }
function methods(p, n) { let s = 0; for (let i = 1; i <= n; i++) s = s + p.add(i); return s }
function floats(n) { let s = 0.5; for (let i = 1; i <= n; i++) s = s * 0.5 + i; return s }
function array(a, n) { let s = 0; for (let i = 0; i < n; i++) a[i] = i * 2; for (let i = 0; i < n; i++) s = s + a[i]; return s }
function joined(n) { let s = 0, k = 0; for (let i = 1; i <= n; i++) { if (i % 2 === 0) k = i; else k = k + 1; s = s + k } return s }
function closures(n) { let s = 0; const up = k => { s = s + k }; for (let i = 1; i <= n; i++) up(i); return s }
function sieve(n) {
  const f = []; let c = 0
  for (let i = 0; i <= n; i++) f[i] = true
  for (let i = 2; i <= n; i++) if (f[i]) { c++; for (let j = i + i; j <= n; j += i) f[j] = false }
  return c
}
function index(a, b, n) { for (let i = 1; i <= n; i++) { const x = i - 0.3 * a[i], k = x | 0; b[i] = a[k + 5] } return b[n] }
function run(n) {
  const p = new Point(1, 2), list = []
  return [count(n), fields(p, n), methods(p, n), floats(n), array(list, n), joined(n), closures(n)]
}
const kept = [], from = Float64Array.from({ length: 520 }, (_, i) => i % 17 / 30), to = new Float64Array(520)
const steps = { count, floats, array: n => array(kept, n), joined, closures, sieve, index: n => index(from, to, n), fields: n => fields(new Point(1, 2), n), methods: n => methods(new Point(1, 2), n) }
const [name, pipe] = process.argv.slice(-2)
const go = (step, calls) => { let r; for (let k = 0; k < calls; k++) r = step(500); console.log(r) }
if (steps[name]) { for (let r = 1; r <= 100; r++) { if (r === 100) require('fs').readFileSync(pipe); go(steps[name], 200) } }
else {
  let out
  for (let r = 0; r < 40; r++) out = run(500)
  console.log(out.join(' '))
}
