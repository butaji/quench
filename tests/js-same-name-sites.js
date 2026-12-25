// Two objects of different shapes with the same property name in one loop: each place in the source keeps its own learned shape,
// whatever order the parts of a statement are compiled in.
function P(x, y) { this.x = x; this.y = y; }
function Q(a, b, x) { this.a = a; this.b = b; this.x = x; }
function copy(p, q, n) { for (let i = 0; i < n; i++) p.x = q.x; return p.x; }
function apart(p, q, n) { for (let i = 0; i < n; i++) { const t = q.x; p.x = t; q.b = p.y; } return p.x + q.b; }
function both(p, q, n) { for (let i = 0; i < n; i++) { p.x += q.x; p.x &= 1023; q.x = q.x + 1 & 7; } return p.x * 10 + q.x; }
function chain(o, n) { let s = 0; for (let i = 0; i < n; i++) s += o.x.x.x - o.y.x; return s; }
function computed(p, q, n) { const k = ["x", "y"]; for (let i = 0; i < n; i++) p[k[i & 1]] = q[k[0]] + (q.x, p.x) * 0; return p.x + p.y; }
let bad = 0;
const is = (name, got, want) => { if (got !== want) { bad++; console.log(name, got, "instead of", want); } };
const plain = (p, q, n) => { let x = p.x, y = q.x; for (let i = 0; i < n; i++) { x = x + y & 1023; y = y + 1 & 7; } return x * 10 + y; };
for (const n of [3, 20000]) {
  is("copy", copy(new P(1, 2), new Q(3, 4, 5), n), 5);
  is("copy back", copy(new Q(1, 2, 9), new P(7, 8), n), 7);
  is("apart", apart(new P(1, 2), new Q(3, 4, 5), n), 7);
  is("both", both(new P(1, 2), new Q(3, 4, 5), n), plain(new P(1, 2), new Q(3, 4, 5), n));
  is("chain", chain(new P(new Q(1, 2, new P(4, 0)), new P(1, 0)), n), 3 * n);
  is("computed", computed(new P(1, 2), new Q(3, 4, 5), n), 10);
}
console.log(bad ? "js same name sites FAIL" : "js same name sites ok");
