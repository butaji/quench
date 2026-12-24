function digits(m) { let t = 0; for (let i = 0; i < m; i++) { let n = i; while (n > 0) { t = t + n % 10; n = Math.floor(n / 10); } } return t; }
console.log(digits(3000));
