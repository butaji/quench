class Point { constructor(x, y) { this.x = x; this.y = y; } }
function moved(p, v, t) {
  const x = p.x + v.x * t, y = p.y + v.y * t;
  if (x > 10) v.x = -v.x;
  if (y > 10) v.y = -v.y;
  p.x = x * 0.5 + 1.25;
  p.y = y * 0.5 + 1.25;
}
const p = new Point(0.5, 0.25), v = new Point(0.125, 0.75);
for (let i = 0; i < 6000000; i++) moved(p, v, 0.5);
console.log(p.x === 2.5625 && p.y === 2.875 ? "ok" : p.x + " " + p.y);
