function gcd(a, b) { while (b !== 0) { const t = a % b; a = b; b = t; } return a; }
function hash(n) { let h = 7; for (let i = 0; i < n; i++) h = (h * 31 + i) % 1000003; return h; }
function neg(n) { let s = 0; for (let i = 0; i < n; i++) s = s - i % 7; return s % 5; }
function half(n) { let s = 0; for (let i = 0; i < n; i++) s = s + (i % 7) / 2; return s; }
function big(n) { let s = 1; for (let i = 0; i < n; i++) s = s * 3 + i % 2; return s; }
function mz(n) { let z = 0; for (let i = 0; i < n; i++) z = (i % 3) * -1; return 1 / z; }
function mz2(n) { let z = 0; for (let i = -4; i < n; i++) z = i % 2; return 1 / z; }
function by0(n) { let s = 0; for (let i = 0; i < n; i++) s = 10 % (i % 3); return s; }
function step(n) { let s = 0; for (let i = 0; i < n; i += 0.5) s = s + i % 3; return s; }
function dn(n) { let c = 0; for (let i = n; i > 0; i--) if (i % 3 === 1) c = c + i; return c; }
function edge(n) { let s = 9007199254740000; for (let i = 0; i < n; i++) s = s + i % 9; return s; }
function vard(n) { let c = 0; for (let i = 2; i < n; i++) { let p = 1; for (let d = 2; d * d <= i; d++) if (i % d === 0) { p = 0; break; } c = c + p; } return c; }
function coll(n) { let k = 0; while (n !== 1) { n = n % 2 === 0 ? n / 2 : 3 * n + 1; k++; } return k; }
console.log(gcd(1071, 462), hash(1000), neg(100), half(100), big(60), mz(10), mz(9), mz2(1), mz2(3), by0(5), by0(7));
console.log(step(20), dn(100), edge(1000), vard(1000), coll(27), gcd(0, 5), gcd(5, 0), gcd(-9, 6), gcd(7.5, 2.5));
function same(a, b) { while (b !== 0) { const c = a % b; a = b; b = c; } return a; }
function again(a, b) { while (b !== 0) { const c = a % b; a = b; b = c; } return a; }
function both(n) { let s = 0.5, t = 65536; for (let i = 1; i < n; i++) { s = same(s, i); t = t + again(i, 3); s = t - (s + s); } return s + t; }
function wide(n) { let s = 0; for (let i = 0; i < n; i++) s = ((s << 5) - s + i) | 0; return s; }
function root(n) { let c = 0; for (let d = -3; d * d < n; d++) c = c + n % (d + 0.5); return c; }
console.log(both(64), wide(100), root(50), Object.is(neg(5), -0));
const edges = [0, -0, 0.5, 1, -1, 3, -3, 2 ** 31, 2 ** 53 - 1, 2 ** 53, 2 ** 53 + 2, -(2 ** 53), 2 ** 63, 2 ** 64, 1e300, 5e-324, Infinity, -Infinity, NaN];
function rem(x, y) { return x % y; }
function shown(x) { return Object.is(x, -0) ? "-0" : "" + x; }
const all = [];
for (const x of edges) for (const y of edges) all.push(shown(rem(x + 0.0, y)));
for (const x of edges) all.push(shown(x % 7), shown(x % 0.5), shown(x % 9007199254740992), shown(x % 9007199254740991));
console.log(all.join(" "));
