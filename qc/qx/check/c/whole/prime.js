function primes(n) { let c = 0; for (let i = 2; i < n; i++) { let p = 1; for (let d = 2; d * d <= i; d++) if (i % d === 0) { p = 0; break; } c = c + p; } return c; }
console.log(primes(3000));
