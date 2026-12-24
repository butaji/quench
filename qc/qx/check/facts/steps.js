class Point {
  constructor(x, y) { this.x = x; this.y = y }
  add(n) { this.x = this.x + n; this.y = this.y + this.x % 7; return this.y }
}
function count(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + i % 3; return s }
function fields(p, n) { for (let i = 1; i <= n; i++) { p.x = p.x + i; p.y = p.y + p.x % 7 } return p.y }
function methods(p, n) { let s = 0; for (let i = 1; i <= n; i++) s = s + p.add(i); return s }
function floats(n) { let s = 0.5; for (let i = 1; i <= n; i++) s = s * 0.5 + i; return s }
function array(n) { const a = []; let s = 0; for (let i = 0; i < n; i++) a[i] = i * 2; for (let i = 0; i < n; i++) s = s + a[i]; return s }
function joined(n) { let s = 0, k = 0; for (let i = 1; i <= n; i++) { if (i % 2 === 0) k = i; else k = k + 1; s = s + k } return s }
function closures(n) { let s = 0; const up = k => { s = s + k }; for (let i = 1; i <= n; i++) up(i); return s }
let out
for (let r = 0; r < 40; r++) {
  const p = new Point(1, 2)
  out = [count(500), fields(p, 500), methods(p, 500), floats(500), array(500), joined(500), closures(500)]
}
console.log(out.join(' '))
