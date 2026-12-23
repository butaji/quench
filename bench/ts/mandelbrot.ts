function escape(cr: number, ci: number, limit: number): number {
  let zr = 0.0, zi = 0.0, i = 0;
  while (i < limit) {
    const r2 = zr * zr, i2 = zi * zi;
    if (r2 + i2 > 4) return i;
    zi = 2 * zr * zi + ci;
    zr = r2 - i2 + cr;
    i++;
  }
  return i;
}

function image(size: number, limit: number): number {
  let sum = 0;
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) sum += escape((2 * x) / size - 1.5, (2 * y) / size - 1, limit);
  return sum;
}

print(image(300, 400));
