function a(i: number, j: number): number { return 1 / (((i + j) * (i + j + 1)) / 2 + i + 1); }

function times(v: number[], out: number[], turned: boolean): void {
  const n = v.length;
  for (let i = 0; i < n; i++) {
    let sum: number = 0;
    for (let j = 0; j < n; j++) sum += (turned ? a(j, i) : a(i, j)) * v[j];
    out[i] = sum;
  }
}

function norm(n: number): number {
  const u: number[] = [], v: number[] = [], w: number[] = [];
  for (let i = 0; i < n; i++) { u.push(1); v.push(0); w.push(0); }
  for (let i = 0; i < 10; i++) { times(u, w, false); times(w, v, true); times(v, w, false); times(w, u, true); }
  let uv: number = 0, vv: number = 0;
  for (let i = 0; i < n; i++) { uv += u[i] * v[i]; vv += v[i] * v[i]; }
  return Math.sqrt(uv / vv);
}

print(norm(500));
