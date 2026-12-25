// A loop reads names of outer scopes once before it runs. A name that something
// changes while the loop runs must still be read anew.
class P { constructor(a, b) { this.x = a; this.y = b; } sum(o) { return this.x + o.x + this.y + o.y; } }
class Q { constructor(a) { this.y = a; this.x = a; } sum(o) { return 1000; } }
const fixed = new P(1, 2);
let moved = new P(1, 2);
let grown = new P(3, 4);
let step = 1;
function plain(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + fixed.sum(fixed)) & 65535; return s; }
function swapped(n, at) { let s = 0; for (let i = 0; i < n; i++) { if (i === at) moved = new Q(5); s = (s + moved.sum(moved)) & 65535; } return s; }
function swap() { moved = new P(7, 8); }
function called(n, at) { let s = 0; for (let i = 0; i < n; i++) { if (i === at) swap(); s = (s + moved.sum(moved)) & 65535; } return s; }
function got(n, at) {
  const o = { get v() { step = 3; return 0; } };
  let s = 0; for (let i = 0; i < n; i++) { if (i === at) s += o.v; s = (s + step * fixed.x) & 65535; } return s;
}
function field(n, at) { let s = 0; for (let i = 0; i < n; i++) { if (i === at) fixed.x = 0.5; s = (s + fixed.x + fixed.y) % 65536; } return s; }
function shaped(n, at) { let s = 0; for (let i = 0; i < n; i++) { if (i === at) grown.z = 9; s = (s + grown.sum(grown)) & 65535; } return s; }
function deep() { const u = new P(2, 3); let v = new P(1, 1); return { set() { v = new P(4, 4); }, run(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + u.sum(v)) & 65535; return s; } }; }
function early(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + late.x) & 65535; return s; }
const same = (got, want, what) => { if (got !== want) throw new Error(what + ': ' + got + ', not ' + want); };
const d = deep();
let threw = 0; try { early(1); } catch (e) { threw = e instanceof ReferenceError ? 1 : 2; }
same(threw, 1, 'a name read before its declaration');
same(early2(0), 0, 'a loop that never runs');
const late = new P(1, 1);
function early2(n) { let s = 0; for (let i = 0; i < n; i++) s = (s + fixed.x) & 65535; return s; }
for (let k = 0; k < 300; k++) {
  same(plain(400), 2400, 'plain'); same(early(400), 400, 'late');
  moved = new P(1, 2); same(swapped(400, -1), 2400, 'not swapped');
  same(called(400, -1), 2400, 'not called');
  step = 1; same(got(400, -1), 400, 'no getter');
  same(field(400, -1), 1200, 'field'); same(shaped(400, -1), 5600, 'shaped');
  same(d.run(400), 2800, 'deep');
}
same(swapped(400, 100), 600 + 300000 % 65536 + 0, 'swapped');
moved = new P(1, 2); same(called(400, 100), 600 + 300 * 30, 'called');
step = 1; same(got(400, 100), 100 + 900, 'getter');
same(field(400, 100), 300 + 750, 'field changed'); fixed.x = 1;
same(shaped(400, 100), 5600, 'shape changed');
d.set(); same(d.run(400), 400 * 13, 'deep set');
same(early2(0), 0, 'no round');
console.log('ok');
