function decays(x: number, dt: number, n: number): number {
  for (let i = 0; i < n; i++) x = x + 0.5 * dt * x;
  return x;
}

function escapes(cx: number, cy: number, most: number): number {
  let x: number = 0, y: number = 0, n = 0;
  while (n < most && x * x + y * y <= 4) {
    const t: number = x * x - y * y + cx;
    y = 2 * x * y + cy;
    x = t;
    n++;
  }
  return n;
}

let sum = 0;
for (let i = 0; i < 40; i++) sum += decays(i, 0.001, 200000) + escapes(i / 100 - 0.2, 0.1, 200000);
print(sum);
