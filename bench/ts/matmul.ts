type Matrix = number[][];

function filled(n: number, seed: number): Matrix {
  const m: Matrix = [];
  for (let i = 0; i < n; i++) { const row: number[] = []; for (let j = 0; j < n; j++) row.push(((i * seed + j) % 17) / 7); m.push(row); }
  return m;
}

function cell(row: number[], b: Matrix, j: number): number {
  let sum = 0.0;
  for (let k = 0; k < row.length; k++) sum += row[k] * b[k][j];
  return sum;
}

function trace(a: Matrix, b: Matrix): number {
  let t: number = 0;
  for (let i = 0; i < a.length; i++) for (let j = 0; j < a.length; j++) t += cell(a[i], b, j) * (i === j ? 1 : 0.5);
  return t;
}

print(trace(filled(260, 3), filled(260, 5)));
