function runTableHash(n, iters) {
  const keys = new Array(n);
  for (let i = 0; i < n; i++) keys[i] = "k_" + (i + 1);
  let total = 0;
  for (let iter = 0; iter < iters; iter++) {
    const t = {};
    for (let i = 0; i < n; i++) t[keys[i]] = i + 1;
    let s = 0;
    for (let i = 0; i < n; i++) s += t[keys[i]];
    total += s;
  }
  return total;
}

console.log(runTableHash(5000, 20));
