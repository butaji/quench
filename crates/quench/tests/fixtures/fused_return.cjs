function step(a, b) {
  return ((a << 5) - a + b) | 0;
}

function fold(n) {
  let x = 0;
  for (let i = 0; i < n; ++i) x = step(x, i);
  return x;
}

console.log(fold(10000));
