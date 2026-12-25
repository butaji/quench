function gcd(a, b) { while (b !== 0) { const t = a % b; a = b; b = t; } return a; }
let s = 0; for (let i = 1; i < 2000; i++) for (let j = 1; j < 1000; j++) s = s + gcd(i, j);
console.log(s);
