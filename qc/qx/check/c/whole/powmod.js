function powmod(b, e, m) { let r = 1; b = b % m; while (e > 0) { if (e % 2 === 1) r = (r * b) % m; b = (b * b) % m; e = (e - e % 2) / 2; } return r; }
let s = 0; for (let i = 0; i < 3000; i++) s = (s + powmod(i, 65537, 1000003)) % 1000003;
console.log(s);
