function A(i, j) {
  const ij = i + j;
  return 1.0 / (ij * (ij + 1) * 0.5 + i + 1);
}

function Av(x, y, N) {
  for (let i = 0; i < N; i++) {
    let a = 0;
    for (let j = 0; j < N; j++) {
      a += x[j] * A(i, j);
    }
    y[i] = a;
  }
}

function Atv(x, y, N) {
  for (let i = 0; i < N; i++) {
    let a = 0;
    for (let j = 0; j < N; j++) {
      a += x[j] * A(j, i);
    }
    y[i] = a;
  }
}

function AtAv(x, y, t, N) {
  Av(x, t, N);
  Atv(t, y, N);
}

const N = 200;
const u = new Array(N).fill(1);
const v = new Array(N).fill(0);
const t = new Array(N).fill(0);
for (let i = 0; i < 10; i++) {
  AtAv(u, v, t, N);
  AtAv(v, u, t, N);
}
let vBv = 0, vv = 0;
for (let i = 0; i < N; i++) {
  vBv += u[i] * v[i];
  vv += v[i] * v[i];
}
console.log(Math.sqrt(vBv / vv).toFixed(9));
