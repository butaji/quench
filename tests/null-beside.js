// A list whose one object stands beside null, and ifs that turn an answer around: what is known behind them has to hold on both ways.
function P(a, b) { this.car = a; this.cdr = b; }
var some = [null, { b: 'a' }], pairs = [new P(1, null), new P(1, new P(2, null)), 5, 'x', null];
var at = Date.now() > 0 ? 0 : 1;
console.log(some[at], some[at] === null, some[1 - at].b, pairs[at].cdr === null, pairs[at + 1].cdr === null);
function depth(x) {
  if (!(x instanceof P)) return 0;
  return 1 + depth(x.cdr);
}
function same(x, y) {
  if (!(x instanceof P)) { if (y instanceof P) return 'n'; return x === y; }
  else if (!(y instanceof P) || x.car !== y.car) return 'm';
  else { var n = 0; while (!(x === null)) { n += x.car; x = x.cdr; } return n; }
}
function not(x) { var r = !(x instanceof P); if (r) return [r, x]; return [r, x.car]; }
function odd(n) { var s = 0; for (var i = 0; i < n; i++) { if (!(i % 2 == 0)) continue; if (!(i < 7)) break; s += i; } return s; }
var out = [];
for (var k = 0; k < 400; k++) {
  var a = pairs[k % 5], b = pairs[(k >> 2) % 5], line = depth(a) + ' ' + same(a, b) + ' ' + not(a) + ' ' + odd(k % 13);
  if (k < 25) out.push(line); else if (out[k % 25] === line) at++;
}
console.log(out.join('\n'));
console.log(at);
