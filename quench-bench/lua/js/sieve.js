function sieve(limit, iters) {
  let count = 0;
  for (let iter = 0; iter < iters; iter++) {
    const flags = new Array(limit + 1);
    for (let i = 2; i <= limit; i++) flags[i] = true;
    count = 0;
    for (let i = 2; i <= limit; i++) {
      if (flags[i]) {
        count++;
        for (let j = i + i; j <= limit; j += i) {
          flags[j] = false;
        }
      }
    }
  }
  return count;
}

console.log(sieve(50000, 10));
