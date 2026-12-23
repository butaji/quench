class Point {
  constructor(x, y) { this.x = x; this.y = y; }
  add(p) { return new Point(this.x + p.x, this.y + p.y); }
}
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
let at = new Point(0, 0), sum = 0;
for (let i = 1; i <= 2000; i++) {
  at = at.add(new Point(i, 1));
  for (let j = 1; j <= 3; j++) sum += j;
  let k = 0;
  while (k < 4) { k++; if (k === 3) sum += k; }
  do { k--; } while (k !== 0);
}
for (const v of [1, 2, 3].map(x => x * 2)) sum += v;
print(fib(16), at.x, at.y, sum);
