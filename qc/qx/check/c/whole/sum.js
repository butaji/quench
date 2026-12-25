function sum(n) { let s = 0; for (let i = 0; i < n; i++) { s = s + i % 7; } return s; }
console.log(sum(3000));
