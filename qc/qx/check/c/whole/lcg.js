function lcg(n) { let x = 42, s = 0; for (let i = 0; i < n; i++) { x = (x * 1103 + 12345) % 65536; s = s + x % 10; } return s; }
console.log(lcg(3000));
